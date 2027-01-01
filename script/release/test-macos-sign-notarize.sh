#!/usr/bin/env bash
# Exercise the release checks without giving the script access to Apple tools.
# Keep this test compatible with macOS's Bash 3.2.
set -euo pipefail

scripts=$(cd "$(dirname "$0")" && pwd)
fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
host=$(uname -s)
mkdir "$fixture/mock" "$fixture/plain" "$fixture/notary work"

# Only ordinary tools used by the checks are available behind the mocks.
for tool in awk bash cat chmod cmp cp date diff dirname grep mkdir mktemp mv python3 rm; do
    ln -s "$(type -P "$tool")" "$fixture/plain/$tool"
done
cat > "$fixture/mock/apple-tool" <<'BASH'
#!/bin/bash
set -euo pipefail
tool=${0##*/}
asked=${1:-}
printf '%s %s\n' "$tool" "$asked" >> "$MOCK_CALLS"
unexpected() {
    printf 'unexpected %s invocation\n' "$tool" >> "$MOCK_CALLS"
    exit 97
}
case "$tool:$asked" in
    'uname:-s')
        [[ $# == 1 ]] || unexpected
        echo Darwin
        ;;
    'cargo:metadata')
        [[ "$*" == "metadata --locked --manifest-path $MOCK_PROJECT/Cargo.toml --format-version 1 --no-deps" ]] || unexpected
        printf '{"packages":[{"name":"alfonso-desktop","version":"1.2.3"}],"target_directory":"/nonexistent"}\n'
        ;;
    'codesign:--sign')
        # Signing is allowed only in the bundle cases, which record every
        # argument so the order and the options can be compared exactly.
        [[ "$MOCK_SIGNING" == yes && -e "${!#}" ]] || unexpected
        {
            printf 'signed'
            printf ' %q' "$@"
            printf '\n'
        } >> "$MOCK_CALLS"
        ;;
    'security:find-identity')
        [[ $# == 4 && "$2" == -v && "$3" == -p && "$4" == codesigning ]] || unexpected
        printf '%s\n' "$MOCK_IDENTITIES"
        ;;
    'security:-i')
        [[ $# == 1 && "$MOCK_QUOTING" == yes ]] || unexpected
        IFS= read -r line || unexpected
        [[ "$line" == '"import" "-P" "spaces \"quotes\" \\ slash $dollar" ' ]] || unexpected
        if IFS= read -r extra; then unexpected; fi
        ;;
    'codesign:--verify')
        if [[ $# == 4 && "$2" == --strict && "$3" == --verbose=2 && "$4" == "$MOCK_APP/Contents/Helpers/ck" ]]; then
            exit "$MOCK_CK_VERIFY_STATUS"
        fi
        [[ $# == 5 && "$2" == --deep && "$3" == --strict && "$4" == --verbose=2 && "$5" == "$MOCK_APP" ]] || unexpected
        exit "$MOCK_VERIFY_STATUS"
        ;;
    'codesign:-dv')
        [[ $# == 3 && "$2" == --verbose=4 ]] || unexpected
        if [[ "$3" == "$MOCK_APP" ]]; then
            printf 'CodeDirectory version=20500 flags=0x%s(runtime)\nIdentifier=%s\nCDHash=%s\nTeamIdentifier=%s\nAuthority=%s\n' \
                "$MOCK_FLAGS" "$MOCK_IDENTIFIER" "$MOCK_SHA" "$MOCK_TEAM" "$MOCK_IDENTITY"
        elif [[ "$3" == "$MOCK_APP/Contents/Helpers/alfonso-desktop-pdf" ]]; then
            printf 'CodeDirectory version=20500 flags=0x%s(runtime)\nIdentifier=%s\nCDHash=%s\nTeamIdentifier=%s\nAuthority=%s\n' \
                "$MOCK_HELPER_FLAGS" "$MOCK_HELPER_IDENTIFIER" "$MOCK_HELPER_SHA" "$MOCK_HELPER_TEAM" "$MOCK_IDENTITY"
        elif [[ "$3" == "$MOCK_APP/Contents/Helpers/alfonso-desktop-drag" ]]; then
            [[ "$MOCK_DRAG_SIGNED" == yes ]] || exit 1
            printf 'CodeDirectory version=20500 flags=0x10000(runtime)\nIdentifier=%s\nTeamIdentifier=%s\n' \
                "$MOCK_DRAG_IDENTIFIER" "$MOCK_DRAG_TEAM"
        elif [[ "$3" == "$MOCK_APP/Contents/PlugIns/AlfonsoDockTile.docktileplugin" ]]; then
            printf 'CodeDirectory version=20500 flags=0x%s(runtime)\nIdentifier=%s\nTeamIdentifier=%s\nAuthority=%s\n' \
                "$MOCK_DOCK_FLAGS" "$MOCK_DOCK_IDENTIFIER" "$MOCK_DOCK_TEAM" "$MOCK_IDENTITY"
        elif [[ "$3" == "$MOCK_APP/Contents/Helpers/ck" ]]; then
            printf 'CodeDirectory version=20500 flags=0x%s(runtime)\nIdentifier=ck\nTeamIdentifier=%s\nAuthority=%s\n' \
                "$MOCK_HELPER_FLAGS" "$MOCK_HELPER_TEAM" "$MOCK_IDENTITY"
        else
            unexpected
        fi
        ;;
    'codesign:-d')
        [[ $# == 4 && "$2" == --entitlements && "$3" == :- ]] || unexpected
        if [[ "$4" == "$MOCK_APP" ]]; then
            cat "$MOCK_ENTITLEMENTS"
        elif [[ "$4" == "$MOCK_APP/Contents/Helpers/alfonso-desktop-pdf" ]]; then
            cat "$MOCK_HELPER_ENTITLEMENTS"
        elif [[ "$4" == "$MOCK_APP/Contents/Helpers/alfonso-desktop-drag" ]]; then
            cat "$MOCK_DRAG_ENTITLEMENTS"
        elif [[ "$4" == "$MOCK_APP/Contents/PlugIns/AlfonsoDockTile.docktileplugin" ]]; then
            cat "$MOCK_DOCK_ENTITLEMENTS"
        else
            unexpected
        fi
        ;;
    'ditto:-c')
        [[ $# == 5 && "$2" == -k && "$3" == --keepParent && "$4" == "$MOCK_APP" &&
            "$5" == "$RUNNER_TEMP"/alfonso-notary.*/Alfonso.zip ]] || unexpected
        : > "$5"
        ;;
    'xcrun:notarytool')
        [[ $# -ge 5 && -z "${APP_STORE_CONNECT_API_KEY+x}" ]] || unexpected
        op=$2 input=$3
        shift 3
        archives=("$RUNNER_TEMP"/alfonso-notary.*/Alfonso.zip)
        [[ ${#archives[@]} == 1 && -f "${archives[0]}" ]] || unexpected
        archive=${archives[0]}
        if [[ "$MOCK_AUTH" == profile ]]; then
            [[ "$1" == --keychain-profile && "$2" == 'mock profile' ]] || unexpected
            [[ ! -e "${archive%/*}/notary.p8" ]] || unexpected
            shift 2
        else
            [[ $# -ge 6 && "$1" == --key && "$2" == "${archive%/*}/notary.p8" &&
                "$3" == --key-id && "$4" == TEST-ID && "$5" == --issuer && "$6" == TEST-ISSUER ]] || unexpected
            python3 - "$2" <<'PY' || unexpected
from pathlib import Path
import sys

key = Path(sys.argv[1])
assert key.stat().st_mode & 0o777 == 0o600
assert key.read_text() == "fake test value\n"
PY
            shift 6
        fi
        printf 'notarytool %s\n' "$op" >> "$MOCK_CALLS"
        # The first $1 requests of this kind get no answer from Apple.
        dropped() {
            local call asked=0
            while read -r call; do
                [[ "$call" != "notarytool $op" ]] || asked=$((asked + 1))
            done < "$MOCK_CALLS"
            [[ "$asked" -le "$1" ]] || return 0
            echo 'Error: HTTPError(statusCode: nil, error: The request timed out.)' >&2
            exit 1
        }
        case "$op" in
            submit)
                [[ "$input" == "$archive" && "$*" == '--output-format json' ]] || unexpected
                dropped "$MOCK_NOTARY_SUBMITS_DROPPED"
                printf '{"id":"%s","message":"Successfully uploaded file"}\n' "$MOCK_SUBMISSION_ID"
                ;;
            wait)
                [[ "$input" == "$MOCK_SUBMISSION_ID" && "$*" == '--timeout 40m --output-format json' ]] || unexpected
                dropped "$MOCK_NOTARY_WAITS_DROPPED"
                printf '{"status":"%s","id":"%s"}\n' "$MOCK_NOTARY_RESULT" "$MOCK_SUBMISSION_ID"
                exit "$MOCK_NOTARY_EXIT"
                ;;
            log)
                [[ "$input" == "$MOCK_SUBMISSION_ID" && $# == 0 ]] || unexpected
                echo 'Notary fixture: rejected'
                ;;
            *) unexpected ;;
        esac
        ;;
    # No test case should staple, invoke Gatekeeper, or sign anything but
    # the bundle cases above.
    *) unexpected ;;
esac
BASH
chmod +x "$fixture/mock/apple-tool"
for tool in security codesign xcrun spctl ditto uname cargo; do
    ln -s apple-tool "$fixture/mock/$tool"
done

export PATH="$fixture/mock:$fixture/plain"
hash -r
unset APP_STORE_CONNECT_API_KEY APP_STORE_CONNECT_API_KEY_ID APP_STORE_CONNECT_API_ISSUER_ID
# In a GitHub job this variable would make the packing scripts take the run
# for a tag build.
unset GITHUB_EVENT_NAME
export MOCK_CALLS="$fixture/calls" RUNNER_TEMP="$fixture/notary work"
export MOCK_APP="$fixture/Alfonso.app" MOCK_BINARY="$fixture/unbundled program" MOCK_HELPER="$fixture/alfonso-desktop-pdf"
export MOCK_DRAG="$fixture/alfonso-desktop-drag"
export MOCK_DOCK_LIBRARY="$fixture/libalfonso_dock_tile.dylib"
export MOCK_SHA=1234567890123456789012345678901234567890
export MOCK_IDENTITY='Developer ID Application: Example (5R5846NBPW)'
export MOCK_IDENTIFIER=io.cortexkit.alfonso.desktop MOCK_FLAGS=10000 MOCK_TEAM=5R5846NBPW MOCK_VERIFY_STATUS=0 MOCK_CK_VERIFY_STATUS=0
export MOCK_ENTITLEMENTS="$scripts/../entitlements.plist" MOCK_QUOTING=no
export MOCK_HELPER_IDENTIFIER=io.cortexkit.alfonso.desktop.pdf-renderer MOCK_HELPER_FLAGS=10000 MOCK_HELPER_TEAM=5R5846NBPW
export MOCK_HELPER_SHA=abcdef0123456789abcdef0123456789abcdef01 MOCK_HELPER_ENTITLEMENTS=/dev/null
export MOCK_DRAG_SIGNED=yes MOCK_DRAG_IDENTIFIER=io.cortexkit.alfonso.desktop.drag-carrier MOCK_DRAG_TEAM=5R5846NBPW
export MOCK_DRAG_ENTITLEMENTS=/dev/null
export MOCK_DOCK_IDENTIFIER=io.cortexkit.alfonso.desktop.dock-tile MOCK_DOCK_FLAGS=10000 MOCK_DOCK_TEAM=5R5846NBPW
export MOCK_DOCK_ENTITLEMENTS=/dev/null
export MOCK_PROJECT MOCK_SIGNING=no
MOCK_PROJECT=$(cd "$scripts/../.." && pwd)
export MOCK_AUTH=profile MOCK_NOTARY_RESULT=Accepted MOCK_NOTARY_EXIT=0
export MOCK_NOTARY_SUBMITS_DROPPED=0 MOCK_NOTARY_WAITS_DROPPED=0
export MOCK_SUBMISSION_ID=11111111-2222-4333-8444-555555555555

source "$scripts/macos-sign-notarize.sh"

# Each case checks status, diagnostic or output, and the complete tool transcript.
run_case() {
    local name=$1 expected_status=$2 expected_output=$3 expected_calls=$4 output status=0
    shift 4
    : > "$MOCK_CALLS"
    output=$("$@" 2>&1) || status=$?
    if [[ "$status" != "$expected_status" || "$output" != *"$expected_output"* ]]; then
        printf '%s: expected exit %s and output containing %s; got exit %s:\n%s\n' \
            "$name" "$expected_status" "$expected_output" "$status" "$output" >&2
        exit 1
    fi
    # Bash 3.2 can close a process substitution's /dev/fd entry before diff opens it.
    { if [[ -n "$expected_calls" ]]; then printf '%s\n' "$expected_calls"; fi; } |
        diff -u - "$MOCK_CALLS" ||
        fail "$name: unexpected tool calls"
    printf 'Passed: %s\n' "$name"
}

mach_header() {
    python3 -c 'import struct,sys; open(sys.argv[1], "wb").write(struct.pack("<8I", 0xfeedfacf, int(sys.argv[2], 16), 0, 2, 0, 0, 0, 0))' "$1" "$2"
    chmod +x "$1"
}
mach_header "$MOCK_BINARY" 100000c
run_case 'missing --commit' 2 'Usage:' '' main --identity - --skip-notarize "$MOCK_BINARY"
run_case 'no PDF reader beside the release executable' 1 "Missing release executable: $MOCK_HELPER" \
    'uname -s' main --commit "$MOCK_SHA" --identity - --skip-notarize "$MOCK_BINARY"
mach_header "$MOCK_HELPER" 1000007
run_case 'mixed reader architecture' 1 'The macOS PDF reader must match arm64' \
    'uname -s' main --commit "$MOCK_SHA" --identity - --skip-notarize "$MOCK_BINARY"
mach_header "$MOCK_HELPER" 100000c
run_case 'no drag carrier beside the release executable' 1 "Missing release executable: $MOCK_DRAG" \
    'uname -s' main --commit "$MOCK_SHA" --identity - --skip-notarize "$MOCK_BINARY"
mach_header "$MOCK_DRAG" 1000007
run_case 'mixed drag carrier architecture' 1 'The macOS drag carrier must match arm64' \
    'uname -s' main --commit "$MOCK_SHA" --identity - --skip-notarize "$MOCK_BINARY"
mach_header "$MOCK_DRAG" 100000c
run_case 'no Dock plug-in beside the release executable' 1 "Missing release library: $MOCK_DOCK_LIBRARY" \
    'uname -s' main --commit "$MOCK_SHA" --identity - --skip-notarize "$MOCK_BINARY"
mach_header "$MOCK_DOCK_LIBRARY" 100000c
run_case 'ad hoc without --skip-notarize' 1 'Ad hoc signing requires --skip-notarize' \
    'uname -s' main --commit "$MOCK_SHA" --identity - "$MOCK_BINARY"

export MOCK_IDENTITIES
other_team="  1) $MOCK_SHA \"Developer ID Application: Example (OTHERTEAM0)\""
release_identity="  2) $MOCK_SHA \"$MOCK_IDENTITY\""
same_hash="  3) $MOCK_SHA \"$MOCK_IDENTITY\""
other_hash="  3) abcdef0123456789abcdef0123456789abcdef01 \"$MOCK_IDENTITY\""
MOCK_IDENTITIES=$other_team
run_case 'no release identity' 1 'No Developer ID Application identity' 'security find-identity' find_release_identity ''
MOCK_IDENTITIES="$other_team"$'\n'"$release_identity"
run_case 'one release identity' 0 "$MOCK_SHA" 'security find-identity' find_release_identity ''
MOCK_IDENTITIES="$release_identity"$'\n'"$same_hash"
run_case 'one identity in two keychains' 0 "$MOCK_SHA" 'security find-identity' find_release_identity ''
MOCK_IDENTITIES="$release_identity"$'\n'"$other_hash"
run_case 'several distinct identities' 1 'Found more than one Developer ID Application identity' \
    'security find-identity' find_release_identity ''

mkdir -p "$MOCK_APP/Contents"
python3 - "$MOCK_APP/Contents/Info.plist" "$fixture/profiled.plist" <<'PY'
from pathlib import Path
import plistlib
import sys

Path(sys.argv[1]).write_bytes(plistlib.dumps({'CFBundleIdentifier': 'io.cortexkit.alfonso.desktop'}))
Path(sys.argv[2]).write_bytes(plistlib.dumps({
    'com.apple.security.device.audio-input': True,
    'com.apple.developer.associated-domains': ['webcredentials:recovery.cortexkit.io'],
    'com.apple.application-identifier': '5R5846NBPW.io.cortexkit.alfonso.desktop',
    'com.apple.developer.team-identifier': '5R5846NBPW',
}))
PY
signature_calls=$'codesign --verify\ncodesign -dv'
entitlement_calls="$signature_calls"$'\ncodesign -d'
MOCK_VERIFY_STATUS=1
run_case 'broken signature seal' 1 'Bundle signature verification failed' 'codesign --verify' \
    verify_signature "$MOCK_APP" - "$scripts"
MOCK_VERIFY_STATUS=0 MOCK_FLAGS=0
run_case 'no hardened runtime' 1 'does not enable hardened runtime' "$signature_calls" \
    verify_signature "$MOCK_APP" - "$scripts"
MOCK_FLAGS=10000 MOCK_IDENTIFIER=io.cortexkit.alfonso.wrong
run_case 'wrong signature identifier' 1 'must both identify io.cortexkit.alfonso.desktop' "$signature_calls" \
    verify_signature "$MOCK_APP" - "$scripts"
MOCK_IDENTIFIER=io.cortexkit.alfonso.desktop MOCK_TEAM=OTHERTEAM0
run_case 'wrong Developer ID team' 1 'not signed with Developer ID Application for team' "$signature_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_TEAM=5R5846NBPW
run_case 'missing Developer ID profile' 1 'lacks the embedded Developer ID profile' "$signature_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
printf 'stand-in for embedded profile\n' > "$MOCK_APP/Contents/embedded.provisionprofile"
run_case 'missing associated domains' 1 'lacks the associated-domains entitlement' "$entitlement_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_ENTITLEMENTS="$fixture/profiled.plist"
run_case 'missing PDF reader in the bundle' 1 'lacks the PDF reader in Contents/Helpers' "$entitlement_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
mkdir "$MOCK_APP/Contents/Helpers"
: > "$MOCK_APP/Contents/Helpers/alfonso-desktop-pdf"
chmod +x "$MOCK_APP/Contents/Helpers/alfonso-desktop-pdf"
helper_calls="$entitlement_calls"$'\ncodesign -dv'
MOCK_HELPER_FLAGS=0
run_case 'PDF reader without hardened runtime' 1 'PDF reader signature does not enable hardened runtime' "$helper_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_HELPER_FLAGS=10000 MOCK_HELPER_IDENTIFIER=io.cortexkit.alfonso.desktop
run_case 'PDF reader signed as the app' 1 'must identify io.cortexkit.alfonso.desktop.pdf-renderer' "$helper_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_HELPER_IDENTIFIER=io.cortexkit.alfonso.desktop.pdf-renderer MOCK_HELPER_TEAM=OTHERTEAM0
run_case 'PDF reader from another team' 1 'PDF reader is not signed with Developer ID Application for team' \
    "$helper_calls" verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_HELPER_TEAM=5R5846NBPW MOCK_HELPER_ENTITLEMENTS="$scripts/../entitlements.plist"
run_case 'PDF reader with entitlements' 1 'PDF reader must claim no entitlements' "$helper_calls"$'\ncodesign -d' \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_HELPER_ENTITLEMENTS=/dev/null
reader_calls="$helper_calls"$'\ncodesign -d'
run_case 'missing drag carrier in the bundle' 1 'lacks the drag carrier in Contents/Helpers' "$reader_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
: > "$MOCK_APP/Contents/Helpers/alfonso-desktop-drag"
chmod +x "$MOCK_APP/Contents/Helpers/alfonso-desktop-drag"
drag_calls="$reader_calls"$'\ncodesign -dv'
MOCK_DRAG_SIGNED=no
run_case 'unsigned drag carrier' 1 'Could not read the drag carrier signature' "$drag_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_DRAG_SIGNED=yes MOCK_DRAG_IDENTIFIER=io.cortexkit.alfonso.desktop
run_case 'drag carrier signed as the app' 1 'must identify io.cortexkit.alfonso.desktop.drag-carrier' "$drag_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_DRAG_IDENTIFIER=io.cortexkit.alfonso.desktop.drag-carrier MOCK_DRAG_TEAM=OTHERTEAM0
run_case 'drag carrier signed for another team' 1 'not signed for the same team as the app' "$drag_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_DRAG_TEAM=5R5846NBPW MOCK_DRAG_ENTITLEMENTS="$scripts/../entitlements.plist"
drag_calls+=$'\ncodesign -d'
run_case 'drag carrier with entitlements' 1 'drag carrier must claim no entitlements' "$drag_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_DRAG_ENTITLEMENTS=/dev/null
# The Dock plug-in, which the bundle must hold, name and have signed.
dock_calls="$drag_calls"$'\ncodesign -dv'
run_case 'missing Dock plug-in in the bundle' 1 'lacks the Dock plug-in in Contents/PlugIns' "$drag_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
dock_plug_in="$MOCK_APP/Contents/PlugIns/AlfonsoDockTile.docktileplugin"
mkdir -p "$dock_plug_in/Contents/MacOS" "$dock_plug_in/Contents/Resources"
: > "$dock_plug_in/Contents/MacOS/AlfonsoDockTile"
: > "$dock_plug_in/Contents/Resources/butter.icns"
run_case 'Dock plug-in the app does not name' 1 'does not name its Dock plug-in' "$drag_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
python3 - "$MOCK_APP/Contents/Info.plist" <<'PY'
from pathlib import Path
import plistlib
import sys

Path(sys.argv[1]).write_bytes(plistlib.dumps({
    'CFBundleIdentifier': 'io.cortexkit.alfonso.desktop',
    'NSDockTilePlugIn': 'AlfonsoDockTile.docktileplugin',
}))
PY
MOCK_DOCK_FLAGS=0
run_case 'Dock plug-in without hardened runtime' 1 'Dock plug-in signature does not enable hardened runtime' \
    "$dock_calls" verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_DOCK_FLAGS=10000 MOCK_DOCK_IDENTIFIER=io.cortexkit.alfonso.desktop
run_case 'Dock plug-in signed as the app' 1 'must identify io.cortexkit.alfonso.desktop.dock-tile' "$dock_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_DOCK_IDENTIFIER=io.cortexkit.alfonso.desktop.dock-tile MOCK_DOCK_TEAM=OTHERTEAM0
run_case 'Dock plug-in from another team' 1 'Dock plug-in is not signed with Developer ID Application for team' \
    "$dock_calls" verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_DOCK_TEAM=5R5846NBPW MOCK_DOCK_ENTITLEMENTS="$scripts/../entitlements.plist"
run_case 'Dock plug-in with entitlements' 1 'Dock plug-in must claim no entitlements' "$dock_calls"$'\ncodesign -d' \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
MOCK_DOCK_ENTITLEMENTS=/dev/null
run_case 'profiled signature CDHash' 0 "$MOCK_SHA" "$dock_calls"$'\ncodesign -d' \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
# An ad hoc signature reports that the team identifier is not set.
MOCK_ENTITLEMENTS="$scripts/../entitlements.plist" MOCK_TEAM='not set' MOCK_DRAG_TEAM='not set'
run_case 'ad hoc signature CDHash' 0 "$MOCK_SHA" "$dock_calls"$'\ncodesign -d' \
    verify_signature "$MOCK_APP" - "$scripts"
MOCK_TEAM=5R5846NBPW MOCK_DRAG_TEAM=5R5846NBPW

# Alfonso Setup: its own identifier, no profile and nothing a profile would
# grant, and the verified ck as the only nested program.
regular_app=$MOCK_APP
export MOCK_APP="$fixture/Alfonso Setup.app"
ck="$fixture/verified ck"
printf 'signed ck fixture\n' > "$ck"
chmod +x "$ck"
mkdir -p "$MOCK_APP/Contents/Helpers"
write_id() {
    python3 -c 'import plistlib, sys; plistlib.dump({"CFBundleIdentifier": sys.argv[2]}, open(sys.argv[1], "wb"))' \
        "$MOCK_APP/Contents/Info.plist" "$1"
}
write_id io.cortexkit.alfonso.desktop
run_case 'setup bundle under the regular identifier' 1 'must both identify io.cortexkit.alfonso.setup' "$signature_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts" "$ck"
write_id io.cortexkit.alfonso.setup
MOCK_IDENTIFIER=io.cortexkit.alfonso.setup
run_case 'setup bundle passed off as the regular app' 1 'must both identify io.cortexkit.alfonso.desktop' "$signature_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts"
: > "$MOCK_APP/Contents/embedded.provisionprofile"
run_case 'setup bundle with a profile' 1 'must carry no provisioning profile' "$signature_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts" "$ck"
rm "$MOCK_APP/Contents/embedded.provisionprofile"
MOCK_ENTITLEMENTS="$fixture/profiled.plist"
run_case 'setup bundle with the passkey domain' 1 'must carry only the microphone entitlement' "$entitlement_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts" "$ck"
MOCK_ENTITLEMENTS="$scripts/../entitlements.plist"
mkdir "$MOCK_APP/Contents/PlugIns"
run_case 'setup bundle with a plug-in' 1 'must carry no plug-in' "$entitlement_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts" "$ck"
rm -r "$MOCK_APP/Contents/PlugIns"
run_case 'setup bundle without ck' 1 'must carry ck, and nothing else' "$entitlement_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts" "$ck"
printf 'another ck\n' > "$MOCK_APP/Contents/Helpers/ck"
chmod +x "$MOCK_APP/Contents/Helpers/ck"
run_case 'setup bundle with another ck' 1 'The packed ck is not the verified one' "$entitlement_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts" "$ck"
cp "$ck" "$MOCK_APP/Contents/Helpers/ck"
ck_calls="$entitlement_calls"$'\ncodesign --verify'
MOCK_CK_VERIFY_STATUS=1
run_case 'ck with a broken signature' 1 'ck signature verification failed' "$ck_calls" \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts" "$ck"
MOCK_CK_VERIFY_STATUS=0 MOCK_HELPER_TEAM=OTHERTEAM0
run_case 'ck from another team' 1 'ck is not signed with Developer ID Application for team' "$ck_calls"$'\ncodesign -dv' \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts" "$ck"
MOCK_HELPER_TEAM=5R5846NBPW MOCK_HELPER_FLAGS=0
run_case 'ck without hardened runtime' 1 'ck signature does not enable hardened runtime' "$ck_calls"$'\ncodesign -dv' \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts" "$ck"
MOCK_HELPER_FLAGS=10000
run_case 'setup bundle signed for release' 0 "$MOCK_SHA" "$ck_calls"$'\ncodesign -dv' \
    verify_signature "$MOCK_APP" "$MOCK_IDENTITY" "$scripts" "$ck"
run_case 'setup bundle signed ad hoc' 0 "$MOCK_SHA" "$ck_calls" \
    verify_signature "$MOCK_APP" - "$scripts" "$ck"
: > "$MOCK_APP/Contents/Helpers/alfonso-desktop-pdf"
run_case 'setup bundle with a second program' 1 'must carry ck, and nothing else' "$entitlement_calls" \
    verify_signature "$MOCK_APP" - "$scripts" "$ck"
export MOCK_APP=$regular_app
MOCK_IDENTIFIER=io.cortexkit.alfonso.desktop

# bundle.sh takes the PDF reader from beside the executable, replaces the copy
# an earlier bundle left, and signs it before the app, with the app's identity,
# keychain and timestamp choice but its own identifier and no entitlements. The
# Dock plug-in is put together and signed between the two, in the same way.
out="$fixture/build output"
mkdir -p "$out/Alfonso.app/Contents/Helpers"
printf 'app fixture\n' > "$out/alfonso-desktop"
printf 'PDF reader fixture\n' > "$out/alfonso-desktop-pdf"
printf 'PDF reader from an earlier bundle\n' > "$out/Alfonso.app/Contents/Helpers/alfonso-desktop-pdf"
printf 'drag carrier fixture\n' > "$out/alfonso-desktop-drag"
printf 'drag carrier from an earlier bundle\n' > "$out/Alfonso.app/Contents/Helpers/alfonso-desktop-drag"
printf 'Dock plug-in fixture\n' > "$out/libalfonso_dock_tile.dylib"
packed_dock="$out/Alfonso.app/Contents/PlugIns/AlfonsoDockTile.docktileplugin/Contents"
mkdir -p "$packed_dock/Resources"
printf 'picture of an earlier bundle\n' > "$packed_dock/Resources/tangerine.icns"
# No bundle may inherit the texts left by an earlier build.
notices=THIRD-PARTY-NOTICES.md
bundled_notices="$out/Alfonso.app/Contents/Resources/$notices"
mkdir -p "${bundled_notices%/*}"
printf 'license texts from an earlier bundle\n' > "$bundled_notices"
chmod +x "$out/alfonso-desktop" "$out/alfonso-desktop-pdf" "$out/alfonso-desktop-drag"
# The complete transcript of one bundle.sh run that signs with $sign_identity:
# the bundle's name and identifier, then any arguments both signatures share.
bundle_calls() {
    local app="$out/$1.app" id=$2
    shift 2
    printf 'uname -s\ncargo metadata\ncodesign --sign\nsigned'
    printf ' %q' --sign "$sign_identity" --force --options runtime --identifier "$id.pdf-renderer" \
        "$@" "$app/Contents/Helpers/alfonso-desktop-pdf"
    printf '\ncodesign --sign\nsigned'
    printf ' %q' --sign "$sign_identity" --force --options runtime --identifier "$id.drag-carrier" \
        "$@" "$app/Contents/Helpers/alfonso-desktop-drag"
    printf '\ncodesign --sign\nsigned'
    printf ' %q' --sign "$sign_identity" --force --options runtime --identifier "$id.dock-tile" \
        "$@" "$app/Contents/PlugIns/AlfonsoDockTile.docktileplugin"
    printf '\ncodesign --sign\nsigned'
    printf ' %q' --sign "$sign_identity" --force --options runtime --identifier "$id" \
        --entitlements "$MOCK_PROJECT/script/entitlements.plist" "$@" "$app"
}
MOCK_SIGNING=yes sign_identity=-
run_case 'development bundle, ad hoc' 0 "$out/Alfonso.app/Contents/MacOS/alfonso-desktop" \
    "$(bundle_calls Alfonso dev.cortexkit.alfonso)" "$scripts/../bundle.sh" "$out/alfonso-desktop"
cmp "$out/Alfonso.app/Contents/Helpers/alfonso-desktop-pdf" "$out/alfonso-desktop-pdf" ||
    fail 'bundle.sh kept the PDF reader an earlier bundle left'
[[ -x "$out/Alfonso.app/Contents/Helpers/alfonso-desktop-pdf" ]] || fail 'The bundled PDF reader is not executable'
cmp "$out/Alfonso.app/Contents/Helpers/alfonso-desktop-drag" "$out/alfonso-desktop-drag" ||
    fail 'bundle.sh kept the drag carrier an earlier bundle left'
[[ -x "$out/Alfonso.app/Contents/Helpers/alfonso-desktop-drag" ]] || fail 'The bundled drag carrier is not executable'
# check_dock_plug_in BUNDLE IDENTIFIER: the plug-in in the bundle that was made last.
check_dock_plug_in() {
    local app="$out/$1.app/Contents" id=$2 plug_in
    plug_in="$app/PlugIns/AlfonsoDockTile.docktileplugin/Contents"
    cmp "$plug_in/MacOS/AlfonsoDockTile" "$out/libalfonso_dock_tile.dylib" ||
        fail 'The bundle does not carry the Dock plug-in'
    diff -r --exclude=README.md --exclude=SHA256SUMS "$plug_in/Resources" "$MOCK_PROJECT/assets/icon/macos/colors" ||
        fail 'The Dock plug-in carries other pictures than those of the colors'
    python3 - "$app/Info.plist" "$plug_in/Info.plist" "$id" <<'PY'
import plistlib
import sys

app, plug_in = (plistlib.load(open(path, 'rb')) for path in sys.argv[1:3])
bundle_id = sys.argv[3]
assert app['CFBundleIdentifier'] == bundle_id, app
assert app['NSDockTilePlugIn'] == 'AlfonsoDockTile.docktileplugin', app
assert plug_in['CFBundleIdentifier'] == bundle_id + '.dock-tile', plug_in
assert plug_in['CFBundleExecutable'] == 'AlfonsoDockTile', plug_in
# Each app's own class name keeps two apps in one Dock apart.
assert plug_in['NSPrincipalClass'] == 'AlfonsoDockTile_' + bundle_id.replace('.', '_'), plug_in
PY
}
check_dock_plug_in Alfonso dev.cortexkit.alfonso
[[ ! -e "$bundled_notices" ]] || fail 'A development bundle kept the license texts of an earlier bundle'
run_case 'review bundle, ad hoc' 0 "$out/Alfonso Review.app/Contents/MacOS/alfonso-desktop" \
    "$(bundle_calls 'Alfonso Review' dev.cortexkit.alfonso.review)" "$scripts/../bundle.sh" --review "$out/alfonso-desktop"
check_dock_plug_in 'Alfonso Review' dev.cortexkit.alfonso.review
run_case 'release bundle without license texts' 1 "No license texts at $out/$notices" \
    $'uname -s\ncargo metadata' "$scripts/../bundle.sh" --release-id "$out/alfonso-desktop"
printf 'license texts fixture\n' > "$out/$notices"
run_case 'release bundle, ad hoc' 0 "$out/Alfonso.app/Contents/MacOS/alfonso-desktop" \
    "$(bundle_calls Alfonso io.cortexkit.alfonso.desktop)" "$scripts/../bundle.sh" --release-id "$out/alfonso-desktop"
check_dock_plug_in Alfonso io.cortexkit.alfonso.desktop
cmp "$bundled_notices" "$out/$notices" || fail 'The release bundle does not carry the license texts'
sign_identity=$MOCK_IDENTITY
printf 'development license texts\n' > "$out/$notices"
run_case 'development bundle, identity without timestamp' 0 "$out/Alfonso.app/Contents/MacOS/alfonso-desktop" \
    "$(bundle_calls Alfonso dev.cortexkit.alfonso)" "$scripts/../bundle.sh" --sign "$MOCK_IDENTITY" "$out/alfonso-desktop"
cmp "$bundled_notices" "$out/$notices" || fail 'The development bundle does not carry its own license texts'
run_case 'release bundle, Developer ID in a keychain' 0 "$out/Alfonso.app/Contents/MacOS/alfonso-desktop" \
    "$(bundle_calls Alfonso io.cortexkit.alfonso.desktop --timestamp --keychain "$fixture/release keychain")" \
    "$scripts/../bundle.sh" --release-id --sign "$MOCK_IDENTITY" --keychain "$fixture/release keychain" "$out/alfonso-desktop"

# --setup makes the setup bundle: only the app is signed, ck is copied in as
# it was verified, and neither a profile nor another bundle's flags fit it.
digest() { python3 -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' "$1"; }
verified_digest=$(digest "$ck")
setup_calls() {
    printf 'uname -s\ncargo metadata\ncodesign --sign\nsigned'
    printf ' %q' --sign "$sign_identity" --force --options runtime --identifier io.cortexkit.alfonso.setup \
        --entitlements "$MOCK_PROJECT/script/entitlements.plist" "$@" "$out/Alfonso Setup.app"
}
check_setup_bundle() {
    local app="$out/Alfonso Setup.app"
    [[ "$(digest "$app/Contents/Helpers/ck")" == "$verified_digest" && -x "$app/Contents/Helpers/ck" ]] ||
        fail 'The setup bundle changed ck'
    [[ "$(digest "$ck")" == "$verified_digest" ]] || fail 'Packing changed the verified ck itself'
    [[ ! -e "$app/Contents/Helpers/alfonso-desktop-pdf" && ! -e "$app/Contents/Helpers/alfonso-desktop-drag" &&
        ! -e "$app/Contents/PlugIns" && ! -e "$app/Contents/embedded.provisionprofile" ]] ||
        fail 'The setup bundle carries more than ck'
    cmp "$app/Contents/MacOS/alfonso-desktop" "$out/alfonso-desktop"
    cmp "$app/Contents/Resources/$notices" "$out/$notices" ||
        fail 'The setup bundle does not carry the license texts of its program'
    python3 - "$app/Contents/Info.plist" <<'PY'
import plistlib
import sys

info = plistlib.load(open(sys.argv[1], 'rb'))
assert info['CFBundleIdentifier'] == 'io.cortexkit.alfonso.setup', info
assert 'NSDockTilePlugIn' not in info, info
assert info['CFBundleName'] == info['CFBundleDisplayName'] == 'Alfonso Setup', info
PY
}
# The license texts of ck come from beside it. A tag build can't do without.
ck_notices="${ck%/*}/ck-$notices"
packed_ck_notices="$out/Alfonso Setup.app/Contents/Resources/ck-$notices"
sign_identity=-
mv "$out/$notices" "$fixture/notices aside"
run_case 'setup bundle without license texts' 1 "No license texts at $out/$notices" \
    $'uname -s\ncargo metadata' "$scripts/../bundle.sh" --setup "$ck" "$out/alfonso-desktop"
mv "$fixture/notices aside" "$out/$notices"
export GITHUB_EVENT_NAME=push
run_case 'setup bundle of a tag build without the license texts of ck' 1 \
    "A tag build of Alfonso Setup needs the license texts of its ck: $ck_notices" \
    $'uname -s\ncargo metadata' "$scripts/../bundle.sh" --setup "$ck" "$out/alfonso-desktop"
[[ ! -e "$out/Alfonso Setup.app" ]] || fail 'A refused setup bundle was begun'
printf 'ck license texts fixture\n' > "$ck_notices"
run_case 'setup bundle, ad hoc, with the license texts of ck' 0 "$out/Alfonso Setup.app/Contents/MacOS/alfonso-desktop" \
    "$(setup_calls)" "$scripts/../bundle.sh" --setup "$ck" "$out/alfonso-desktop"
check_setup_bundle
cmp "$packed_ck_notices" "$ck_notices" || fail 'The setup bundle does not carry the license texts of ck'
unset GITHUB_EVENT_NAME
rm "$ck_notices"
run_case 'setup bundle, ad hoc, no license texts of ck' 0 \
    "Alfonso Setup is packed without the license texts of its ck: $ck_notices" \
    "$(setup_calls)" "$scripts/../bundle.sh" --setup "$ck" "$out/alfonso-desktop"
check_setup_bundle
[[ ! -e "$packed_ck_notices" ]] || fail 'A setup bundle kept the license texts of an earlier ck'
printf 'ck license texts fixture\n' > "$ck_notices"
sign_identity=$MOCK_IDENTITY
run_case 'setup bundle, Developer ID in a keychain' 0 "$out/Alfonso Setup.app/Contents/MacOS/alfonso-desktop" \
    "$(setup_calls --timestamp --keychain "$fixture/release keychain")" \
    "$scripts/../bundle.sh" --setup "$ck" --sign "$MOCK_IDENTITY" --keychain "$fixture/release keychain" "$out/alfonso-desktop"
check_setup_bundle
cmp "$packed_ck_notices" "$ck_notices" || fail 'The signed setup bundle does not carry the license texts of ck'
run_case 'setup bundle with a provisioning profile' 2 'Run script/bundle.sh' 'uname -s' \
    "$scripts/../bundle.sh" --setup "$ck" --sign "$MOCK_IDENTITY" --profile "$MOCK_BINARY" "$out/alfonso-desktop"
run_case 'setup bundle as the regular release' 2 'Run script/bundle.sh' 'uname -s' \
    "$scripts/../bundle.sh" --setup "$ck" --release-id "$out/alfonso-desktop"
run_case 'setup bundle as the review copy' 2 'Run script/bundle.sh' 'uname -s' \
    "$scripts/../bundle.sh" --setup "$ck" --review "$out/alfonso-desktop"
run_case 'setup bundle without its ck' 1 "No ck program at $fixture/missing" \
    $'uname -s\ncargo metadata' "$scripts/../bundle.sh" --setup "$fixture/missing" "$out/alfonso-desktop"

mv "$out/libalfonso_dock_tile.dylib" "$fixture/plug-in aside"
run_case 'no Dock plug-in beside the executable' 1 "No built Dock plug-in at $out/libalfonso_dock_tile.dylib" \
    $'uname -s\ncargo metadata' "$scripts/../bundle.sh" --release-id "$out/alfonso-desktop"
mv "$fixture/plug-in aside" "$out/libalfonso_dock_tile.dylib"
mv "$out/alfonso-desktop-drag" "$fixture/drag aside"
run_case 'no drag carrier beside the executable' 1 "No built drag carrier at $out/alfonso-desktop-drag" \
    $'uname -s\ncargo metadata' "$scripts/../bundle.sh" "$out/alfonso-desktop"
mv "$fixture/drag aside" "$out/alfonso-desktop-drag"
rm "$out/alfonso-desktop-pdf"
run_case 'no PDF reader beside the executable' 1 "No built PDF reader at $out/alfonso-desktop-pdf" \
    $'uname -s\ncargo metadata' "$scripts/../bundle.sh" "$out/alfonso-desktop"
MOCK_SIGNING=no

check_notary_cleanup() {
    if compgen -G "$RUNNER_TEMP/*" > /dev/null; then
        fail 'Notarization left a temporary file or directory'
    fi
}
# The waits between two requests are counted, not waited for.
sleep() { printf 'sleep %s\n' "$1" >> "$MOCK_CALLS"; }
upload=$'\nxcrun notarytool\nnotarytool submit'
question=$'\nxcrun notarytool\nnotarytool wait'
pause=$'\nsleep 30'
submit_calls="ditto -c$upload$question"
log_calls="$submit_calls"$'\nxcrun notarytool\nnotarytool log'
run_case 'keychain profile, accepted' 0 '' "$submit_calls" submit_for_notarization "$MOCK_APP" 'mock profile'
check_notary_cleanup
MOCK_NOTARY_SUBMITS_DROPPED=1 MOCK_NOTARY_WAITS_DROPPED=2
run_case 'dropped requests asked again, accepted' 0 '' \
    "ditto -c$upload$pause$upload$question$pause$question$pause$question" \
    submit_for_notarization "$MOCK_APP" 'mock profile'
check_notary_cleanup
MOCK_NOTARY_SUBMITS_DROPPED=3 MOCK_NOTARY_WAITS_DROPPED=0
run_case 'an upload that never arrives' 1 'Apple did not take the notarization submission' \
    "ditto -c$upload$pause$upload$pause$upload$pause" \
    submit_for_notarization "$MOCK_APP" 'mock profile'
check_notary_cleanup
MOCK_NOTARY_SUBMITS_DROPPED=0
MOCK_NOTARY_RESULT=Invalid
run_case 'keychain profile, rejected with log' 1 'Notary fixture: rejected' "$log_calls" \
    submit_for_notarization "$MOCK_APP" 'mock profile'
check_notary_cleanup
export APP_STORE_CONNECT_API_KEY='fake test value' APP_STORE_CONNECT_API_KEY_ID=TEST-ID APP_STORE_CONNECT_API_ISSUER_ID=TEST-ISSUER
MOCK_AUTH=key MOCK_NOTARY_EXIT=1
run_case 'private API key file, tool error with log' 1 'Notary fixture: rejected' "$log_calls" \
    submit_for_notarization "$MOCK_APP" ''
check_notary_cleanup
unset APP_STORE_CONNECT_API_KEY APP_STORE_CONNECT_API_KEY_ID APP_STORE_CONNECT_API_ISSUER_ID

# Load only the quoting helper, not the workflow step that imports a certificate.
python3 - "$scripts/../../.github/workflows/package-release.yml" "$fixture/quoting.sh" <<'PY'
from pathlib import Path
import re
import sys

workflow = Path(sys.argv[1]).read_text()
function = re.search(r"(?m)^([ ]+)security_command\(\) \{\n[\s\S]*?^\1\}\n", workflow)
if function is None:
    sys.exit("Could not find the workflow's security_command function")
Path(sys.argv[2]).write_text(function[0])
PY
# shellcheck source=/dev/null
source "$fixture/quoting.sh"
MOCK_QUOTING=yes
# The fixture deliberately passes a literal dollar sign to the workflow helper.
# shellcheck disable=SC2016
run_case 'certificate password on stdin, not argv' 0 '' 'security -i' \
    security_command import -P 'spaces "quotes" \ slash $dollar'
run_case 'line breaks rejected before calling security' 1 'cannot take arguments with line breaks' '' \
    security_command import -P $'newline\nnot allowed'

if [[ "$host" != Darwin ]]; then
    echo 'native-test-macos-sign-notarize.sh (ad hoc signing, runtime, identifier and seal): skipped: needs macOS'
fi

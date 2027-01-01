#!/usr/bin/env bash
# Build on a Mac with TARGET=aarch64-apple-darwin or TARGET=x86_64-apple-darwin:
#   cargo build --locked --release --bin alfonso-desktop --target "$TARGET"
#   cargo build --locked --release -p alfonso-pdf-renderer --bin alfonso-desktop-pdf --target "$TARGET"
#   cargo build --locked --release -p alfonso-drag-carrier --bin alfonso-desktop-drag --target "$TARGET"
#   cargo build --locked --release -p alfonso-dock-tile --target "$TARGET"
# Bring the executables and libalfonso_dock_tile.dylib back to one fresh directory and use a checkout at the
# build's commit, with the same bundle version as on the server.
# Put THIRD-PARTY-NOTICES.md beside them, written from that checkout by the
# notices step the release workflow names; licenses/README.md has the command.
# On the Mac with the Developer ID certificate and a notarytool keychain profile:
#   script/release/macos-sign-notarize.sh --commit "$(git rev-parse HEAD)" --notary-profile 'Alfonso-notary' /path/to/alfonso-desktop
# Replace Alfonso-notary with the saved profile's name. The archive and its
# checksum go in dist/ unless --dist names another directory.
# For Alfonso Setup, prepare a copy beside alfonso-desktop before signing:
#   python3 script/release/mac-setup-program.py /path/to/alfonso-desktop /path/to/alfonso-setup
# Pass alfonso-setup as the executable and --setup-ck CK for the program
# verified by script/first-install/take-ck.py.
# Keep this script compatible with macOS's Bash 3.2.
set -euo pipefail
# The workflow supplies private material in the environment.
set +x

fail() { printf '%s\n' "$*" >&2; exit 1; }

usage() {
    echo 'Usage: macos-sign-notarize.sh --commit SHA [--identity IDENTITY] [--notary-profile NAME] [--skip-notarize] [--dist DIRECTORY] (path/to/alfonso-desktop | --setup-ck CK path/to/alfonso-setup)' >&2
    exit 2
}

find_release_identity() {
    local keychain=$1 identities
    set --
    if [[ -n "$keychain" ]]; then set -- "$keychain"; fi
    # A certificate can appear in more than one keychain in the search list.
    identities=$(security find-identity -v -p codesigning "$@" |
        awk '/"Developer ID Application: .* \(5R5846NBPW\)"$/ && !seen[toupper($2)]++ { print $2 }') ||
        fail 'Could not look up Developer ID Application identities'
    [[ -n "$identities" ]] || fail 'No Developer ID Application identity for team 5R5846NBPW was found'
    [[ "$identities" =~ ^[[:xdigit:]]{40}$ ]] ||
        fail 'Found more than one Developer ID Application identity for team 5R5846NBPW; pass --identity'
    printf '%s\n' "$identities"
}

plist_value() {
    python3 -c 'import plistlib, sys; print(plistlib.load(sys.stdin.buffer)[sys.argv[1]])' \
        "$2" < "$1/Contents/Info.plist"
}

# Whether a program is signed for release by the team, from its signature's
# details as codesign prints them.
signed_by_team() {
    grep -Fxq 'TeamIdentifier=5R5846NBPW' <<< "$1" &&
        grep -Eq '^Authority=Developer ID Application: .* \(5R5846NBPW\)$' <<< "$1"
}

# Refuse a missing or ambiguous identity, including in a universal build.
build_uuid() {
    local listing
    listing=$(dwarfdump --uuid "$1") || return 1
    python3 -c '
import re, sys
ids = re.findall(r"^UUID: ([0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}) \(", sys.stdin.read(), re.I | re.M)
if len(ids) != 1:
    sys.exit(1)
print(ids[0].upper())' <<< "$listing"
}

# The one program nested in Alfonso Setup is the given CK, byte for byte, so
# with the signature it was released with.
verify_setup_helper() {
    local app=$1 identity=$2 ck=$3 details directory
    local flags=' flags=(0x[[:xdigit:]]+)\('
    local packed="$app/Contents/Helpers/ck"
    local -a helpers
    helpers=("$app/Contents/Helpers/"*)
    [[ ${#helpers[@]} == 1 && "${helpers[0]}" == "$packed" && -f "$packed" && -x "$packed" ]] ||
        fail 'Alfonso Setup must carry ck, and nothing else, in Contents/Helpers'
    cmp -s "$ck" "$packed" || fail 'The packed ck is not the verified one'
    codesign --verify --strict --verbose=2 "$packed" >&2 || fail 'ck signature verification failed'
    if [[ "$identity" != - ]]; then
        details=$(codesign -dv --verbose=4 "$packed" 2>&1) || fail 'Could not read the ck signature'
        signed_by_team "$details" ||
            fail 'ck is not signed with Developer ID Application for team 5R5846NBPW'
        directory=$(awk '/^CodeDirectory / { print; exit }' <<< "$details")
        # Apple notarizes no bundle with a program that lacks it.
        [[ "$directory" =~ $flags ]] && (( BASH_REMATCH[1] & 0x10000 )) ||
            fail 'The ck signature does not enable hardened runtime'
    fi
}

# The PDF reader nested in the bundle has its own signature, which the
# bundle's seal covers. It must have the app's team and hardened runtime,
# its own identifier, and no entitlements at all.
verify_pdf_reader() {
    local app=$1 identity=$2 helper helper_details directory
    local flags=' flags=(0x[[:xdigit:]]+)\('
    helper="$app/Contents/Helpers/alfonso-desktop-pdf"
    [[ -f "$helper" && -x "$helper" ]] || fail 'The bundle lacks the PDF reader in Contents/Helpers'
    helper_details=$(codesign -dv --verbose=4 "$helper" 2>&1) || fail 'Could not read the PDF reader signature'
    directory=$(awk '/^CodeDirectory / { print; exit }' <<< "$helper_details")
    [[ "$directory" =~ $flags ]] && (( BASH_REMATCH[1] & 0x10000 )) ||
        fail 'The PDF reader signature does not enable hardened runtime'
    grep -Fxq "Identifier=io.cortexkit.alfonso.desktop.pdf-renderer" <<< "$helper_details" ||
        fail 'The PDF reader signature must identify io.cortexkit.alfonso.desktop.pdf-renderer'
    if [[ "$identity" != - ]]; then
        signed_by_team "$helper_details" ||
            fail 'The PDF reader is not signed with Developer ID Application for team 5R5846NBPW'
    fi
    # A program signed without entitlements shows none, or at most an empty list.
    codesign -d --entitlements :- "$helper" 2>/dev/null | python3 -c '
import plistlib, sys
data = sys.stdin.buffer.read()
sys.exit(1 if data.strip() and plistlib.loads(data) else 0)
' || fail 'The PDF reader must claim no entitlements'
}

# The Dock plug-in is code that the app's seal covers too, under its own
# signature: the app's team and hardened runtime, its own identifier and no
# entitlements. The app must name it, or the Dock never loads it.
verify_dock_plug_in() {
    local app=$1 identity=$2 plug_in details directory named
    local flags=' flags=(0x[[:xdigit:]]+)\('
    named=AlfonsoDockTile.docktileplugin
    plug_in="$app/Contents/PlugIns/$named"
    [[ -f "$plug_in/Contents/MacOS/AlfonsoDockTile" && -f "$plug_in/Contents/Resources/butter.icns" ]] ||
        fail 'The bundle lacks the Dock plug-in in Contents/PlugIns'
    [[ "$(plist_value "$app" NSDockTilePlugIn 2>/dev/null)" == "$named" ]] ||
        fail 'The bundle does not name its Dock plug-in'
    details=$(codesign -dv --verbose=4 "$plug_in" 2>&1) || fail 'Could not read the Dock plug-in signature'
    directory=$(awk '/^CodeDirectory / { print; exit }' <<< "$details")
    [[ "$directory" =~ $flags ]] && (( BASH_REMATCH[1] & 0x10000 )) ||
        fail 'The Dock plug-in signature does not enable hardened runtime'
    grep -Fxq "Identifier=io.cortexkit.alfonso.desktop.dock-tile" <<< "$details" ||
        fail 'The Dock plug-in signature must identify io.cortexkit.alfonso.desktop.dock-tile'
    if [[ "$identity" != - ]]; then
        signed_by_team "$details" ||
            fail 'The Dock plug-in is not signed with Developer ID Application for team 5R5846NBPW'
    fi
    codesign -d --entitlements :- "$plug_in" 2>/dev/null | python3 -c '
import plistlib, sys
data = sys.stdin.buffer.read()
sys.exit(1 if data.strip() and plistlib.loads(data) else 0)
' || fail 'The Dock plug-in must claim no entitlements'
}

# With a fourth argument, the verified CK, the bundle must be Alfonso Setup.
verify_signature() {
    local app=$1 identity=$2 scripts=$3 setup_ck=${4:-} details directory bundle_id cdhash
    local expected_id=io.cortexkit.alfonso.desktop
    if [[ -n "$setup_ck" ]]; then expected_id=io.cortexkit.alfonso.setup; fi
    local flags=' flags=(0x[[:xdigit:]]+)\('
    codesign --verify --deep --strict --verbose=2 "$app" >&2 || fail 'Bundle signature verification failed'
    details=$(codesign -dv --verbose=4 "$app" 2>&1) || fail 'Could not read the bundle signature'
    # CS_RUNTIME is the code directory flag for the hardened runtime.
    directory=$(awk '/^CodeDirectory / { print; exit }' <<< "$details")
    [[ "$directory" =~ $flags ]] && (( BASH_REMATCH[1] & 0x10000 )) ||
        fail 'The signature does not enable hardened runtime'
    bundle_id=$(plist_value "$app" CFBundleIdentifier) || fail 'Could not read the bundle identifier'
    [[ "$bundle_id" == "$expected_id" ]] && grep -Fxq "Identifier=$bundle_id" <<< "$details" ||
        fail "The bundle and its signature must both identify $expected_id"
    set --
    if [[ "$identity" != - ]]; then
        signed_by_team "$details" ||
            fail 'The bundle is not signed with Developer ID Application for team 5R5846NBPW'
        if [[ -z "$setup_ck" ]]; then
            [[ -s "$app/Contents/embedded.provisionprofile" ]] || fail 'The bundle lacks the embedded Developer ID profile'
            set -- --require-profile
        fi
    fi
    if [[ -n "$setup_ck" ]]; then
        [[ ! -e "$app/Contents/embedded.provisionprofile" ]] || fail 'Alfonso Setup must carry no provisioning profile'
        set -- --forbid-profile
    fi
    # The allowlist rejects unneeded entitlements, including any that weaken the hardened runtime.
    codesign -d --entitlements :- "$app" 2>/dev/null | python3 "$scripts/entitlements.py" "$@" ||
        fail 'Bundle entitlement verification failed'
    if [[ -n "$setup_ck" ]]; then
        [[ ! -e "$app/Contents/PlugIns" ]] || fail 'Alfonso Setup must carry no plug-in'
        verify_setup_helper "$app" "$identity" "$setup_ck"
    else
        verify_pdf_reader "$app" "$identity"
        source "$scripts/check-macos-package.sh"
        check_macos_drag_carrier "$app" "$bundle_id" "$details" || fail 'Drag carrier signature verification failed'
        verify_dock_plug_in "$app" "$identity"
    fi
    cdhash=$(awk -F= '/^CDHash=/ { print $2 }' <<< "$details")
    [[ "$cdhash" =~ ^[[:xdigit:]]{40}$ ]] || fail 'Could not read the bundle CDHash'
    printf '%s\n' "$cdhash"
}

# Prints the `id` or the `status` of what notarytool answered in the file $2,
# or fails when the file holds no such answer, as after a dropped request.
notary_answer() {
    python3 - "$1" "$2" <<'PY'
import json
import sys
import uuid

field, path = sys.argv[1:]
try:
    with open(path) as answer:
        value = json.load(answer)[field]
    if field == "id":
        print(uuid.UUID(value))
    else:
        print({"Accepted": "accepted"}.get(value, "refused"))
except (AttributeError, KeyError, TypeError, ValueError):
    sys.exit(1)
PY
}

submit_for_notarization() (
    local app=$1 notary_profile=$2 work cleanup status=0 outcome='' id=''
    local -a credentials
    work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/alfonso-notary.XXXXXX")
    # Bash 3 can leave the function's local scope before running the EXIT trap.
    printf -v cleanup 'rm -rf -- %q' "$work"
    # shellcheck disable=SC2064
    trap "$cleanup" EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM

    if [[ -n "$notary_profile" ]]; then
        credentials=(--keychain-profile "$notary_profile")
    else
        : "${APP_STORE_CONNECT_API_KEY:?Set APP_STORE_CONNECT_API_KEY or pass --notary-profile}"
        : "${APP_STORE_CONNECT_API_KEY_ID:?Set APP_STORE_CONNECT_API_KEY_ID for notarization}"
        : "${APP_STORE_CONNECT_API_ISSUER_ID:?Set APP_STORE_CONNECT_API_ISSUER_ID for notarization}"
        (umask 077; printf '%s\n' "$APP_STORE_CONNECT_API_KEY" > "$work/notary.p8")
        credentials=(--key "$work/notary.p8" --key-id "$APP_STORE_CONNECT_API_KEY_ID" --issuer "$APP_STORE_CONNECT_API_ISSUER_ID")
    fi
    unset APP_STORE_CONNECT_API_KEY

    ditto -c -k --keepParent "$app" "$work/Alfonso.zip"
    # Apple's service sometimes drops one request. A submission it took stands
    # all the same, so it is asked about again, not built and sent anew.
    for _ in 1 2 3; do
        xcrun notarytool submit "$work/Alfonso.zip" "${credentials[@]}" \
            --output-format json > "$work/submission.json" || true
        id=$(notary_answer id "$work/submission.json") && break
        id=
        sleep 30
    done
    [[ -n "$id" ]] || fail 'Apple did not take the notarization submission'
    for _ in 1 2 3 4 5 6 7 8; do
        status=0
        xcrun notarytool wait "$id" "${credentials[@]}" --timeout 40m \
            --output-format json > "$work/result.json" || status=$?
        outcome=$(notary_answer status "$work/result.json") && break
        outcome=
        sleep 30
    done
    if [[ "$status" == 0 && "$outcome" == accepted ]]; then
        return 0
    fi
    xcrun notarytool log "$id" "${credentials[@]}" >&2 ||
        echo 'Could not retrieve the notarization log' >&2
    fail 'Apple did not accept the notarization submission'
)

main() {
    local binary='' commit='' identity='' keychain='' build_label='' notary_profile='' dist=dist skip=false
    local setup_ck='' scripts program app version cdhash program_digest archive_digest signing helper arch
    local product=alfonso-desktop
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --commit|--identity|--keychain|--build-label|--notary-profile|--dist|--setup-ck)
                [[ -n "${2:-}" ]] || usage
                case "$1" in
                    --commit) commit=$2 ;;
                    --identity) identity=$2 ;;
                    --keychain) keychain=$2 ;;
                    --build-label) build_label=$2 ;;
                    --notary-profile) notary_profile=$2 ;;
                    --dist) dist=$2 ;;
                    --setup-ck) setup_ck=$2 ;;
                esac
                shift
                ;;
            --skip-notarize) skip=true ;;
            --)
                [[ $# == 2 && -z "$binary" ]] || usage
                binary=$2
                break
                ;;
            -*) usage ;;
            *) [[ -z "$binary" ]] || usage; binary=$1 ;;
        esac
        shift
    done
    [[ -n "$binary" && "$commit" =~ ^([[:xdigit:]]{40}|[[:xdigit:]]{64})$ ]] || usage
    [[ "$(uname -s)" == Darwin ]] || fail 'Run macOS release signing on a Mac'
    # Only the shell needs the key contents to write the private temporary file.
    export -n APP_STORE_CONNECT_API_KEY
    [[ "$binary" == /* ]] || binary="$PWD/$binary"
    [[ "$dist" == /* ]] || dist="$PWD/$dist"
    [[ -f "$binary" && -x "$binary" ]] || fail "Missing release executable: $binary"
    scripts=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
    arch=$(python3 "$scripts/check-macos-binary.py" "$binary") || fail 'Could not read the release executable architecture'
    if [[ -n "$setup_ck" ]]; then
        [[ "$setup_ck" == /* ]] || setup_ck="$PWD/$setup_ck"
        [[ -f "$setup_ck" && -x "$setup_ck" ]] || fail "Missing ck program: $setup_ck"
        [[ $(python3 "$scripts/check-macos-binary.py" "$setup_ck") == "$arch" ]] || fail "The packed ck must match $arch"
        # A different bundle ID alone does not distinguish the apps in
        # macOS local network prompts. Compare the build UUIDs of the
        # app and the installer before signing the installer.
        local regular_id setup_id
        [[ $(python3 "$scripts/check-macos-binary.py" "${binary%/*}/alfonso-desktop") == "$arch" ]] ||
            fail "Alfonso and Alfonso Setup must target the same processor ($arch)"
        regular_id=$(build_uuid "${binary%/*}/alfonso-desktop") || fail 'Missing Alfonso build UUID'
        setup_id=$(build_uuid "$binary") || fail 'Missing Alfonso Setup build UUID'
        [[ "$regular_id" != "$setup_id" ]] || fail 'Alfonso and Alfonso Setup share a build UUID'
        product=alfonso-setup
    else
        # bundle.sh takes the PDF reader from beside the app's executable.
        helper="${binary%/*}/alfonso-desktop-pdf"
        [[ -f "$helper" && -x "$helper" ]] || fail "Missing release executable: $helper"
        [[ $(python3 "$scripts/check-macos-binary.py" "$helper") == "$arch" ]] || fail "The macOS PDF reader must match $arch"
        helper="${binary%/*}/alfonso-desktop-drag"
        [[ -f "$helper" && -x "$helper" ]] || fail "Missing release executable: $helper"
        [[ $(python3 "$scripts/check-macos-binary.py" "$helper") == "$arch" ]] || fail "The macOS drag carrier must match $arch"
        # It takes the Dock plug-in's library from there too.
        helper="${binary%/*}/libalfonso_dock_tile.dylib"
        [[ -f "$helper" ]] || fail "Missing release library: $helper"
        [[ $(python3 "$scripts/check-macos-binary.py" "$helper") == "$arch" ]] || fail "The Dock plug-in must match $arch"
    fi

    if [[ -z "$identity" ]]; then
        identity=$(find_release_identity "$keychain")
    fi
    if [[ "$identity" == - && "$skip" != true ]]; then
        fail 'Ad hoc signing requires --skip-notarize'
    fi
    if [[ -n "$setup_ck" ]]; then set -- --setup "$setup_ck"; else set -- --release-id; fi
    set -- "$@" --sign "$identity"
    if [[ -n "$build_label" ]]; then set -- "$@" --build-label "$build_label"; fi
    if [[ -n "$keychain" ]]; then set -- "$@" --keychain "$keychain"; fi
    if [[ "$identity" != - ]]; then
        if [[ -z "$setup_ck" ]]; then
            # A Developer ID profile gives Alfonso the associated domain its recovery passkey needs.
            set -- "$@" --profile "$scripts/Alfonso_Desktop_Developer_ID.provisionprofile"
        fi
        signing='Developer ID Application (team 5R5846NBPW)'
    else
        signing='ad hoc'
    fi

    # The bundle may be installed by a different user, such as an administrator.
    umask 022
    program=$("$scripts/../bundle.sh" "$@" "$binary")
    app=${program%/Contents/MacOS/alfonso-desktop}
    cdhash=$(verify_signature "$app" "$identity" "$scripts" "$setup_ck")
    version=$(plist_value "$app" CFBundleShortVersionString)
    program_digest=$(shasum -a 256 < "$program")
    printf 'Version: %s\nCommit: %s\nCDHash: %s\nSigned program SHA-256: %s\n' \
        "$version" "$commit" "$cdhash" "${program_digest%% *}"

    if [[ "$skip" == true ]]; then
        signing="$signing; signature checks passed, notarization skipped"
    else
        submit_for_notarization "$app" "$notary_profile"
        xcrun stapler staple "$app"
        xcrun stapler validate "$app"
        spctl --assess --type execute -vv "$app"
        # Zip and hash the stapled bundle, not the copy sent to the notary service.
        bash "$scripts/package-unix-archives.sh" darwin "$arch" "$(dirname "$app")" "$dist" ${setup_ck:+"$setup_ck"}
        archive_digest=$(< "$dist/$product-darwin-$arch.zip.sha256")
        printf 'Final archive SHA-256: %s\n' "${archive_digest%% *}"
        signing="$signing; notarized and stapled"
    fi
    if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
        printf 'macOS signing of %s: %s.\n' "$product" "$signing" >> "$GITHUB_STEP_SUMMARY"
    fi
    printf 'macOS signing: %s.\n' "$signing"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
    main "$@"
fi

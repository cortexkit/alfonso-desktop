#!/usr/bin/env bash
# The native smoke check signs a test program, and a stand-in for the
# PDF reader bundled with it, without credentials.
# Keep this test compatible with macOS's Bash 3.2.
set -euo pipefail

if [[ "$(uname -s)" != Darwin ]]; then
    echo 'native-test-macos-sign-notarize.sh (ad hoc signing, runtime, identifier and seal): skipped: needs macOS'
    exit 0
fi
if [[ $# != 1 || "$1" != --allow-ad-hoc-signing ]]; then
    echo 'Refusing to sign a fixture without --allow-ad-hoc-signing; run it on a Mac.' >&2
    exit 2
fi

started=$SECONDS
# In a GitHub job this variable would make the packing scripts take the run
# for a tag build.
unset GITHUB_EVENT_NAME
scripts=$(cd "$(dirname "$0")" && pwd)
cpu=$(uname -m)
case "$cpu" in
    arm64) arch=arm64 ;;
    x86_64) arch=x64 ;;
    *) echo "Unsupported Mac processor: $cpu" >&2; exit 1 ;;
esac
fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
mkdir "$fixture/build output" "$fixture/no-keychain"
binary="$fixture/build output/alfonso-desktop"
cc -arch "$cpu" -x c -o "$binary" - <<'C'
int main(void) { return 0; }
C
# A different program stands in for the PDF reader, which bundle.sh takes
# from beside the app's executable.
cc -arch "$cpu" -x c -o "$fixture/build output/alfonso-desktop-pdf" - <<'C'
int main(void) { return 1; }
C
cc -arch "$cpu" -x c -o "$fixture/build output/alfonso-desktop-drag" - <<'C'
int main(void) { return 2; }
C
# An empty library stands in for the Dock plug-in, whose own test is
# script/test-dock-tile.sh.
cc -arch "$cpu" -dynamiclib -x c -o "$fixture/build output/libalfonso_dock_tile.dylib" - <<'C'
int alfonso_test_plug_in(void) { return 0; }
C

# The license texts a release bundle carries, which bundle.sh takes from there too.
printf 'license texts fixture\n' > "$fixture/build output/THIRD-PARTY-NOTICES.md"

# Treat any attempt to use the keychain, notarize or assess an app as a test failure.
cat > "$fixture/no-keychain/security" <<'BASH'
#!/bin/bash
printf '%s\n' "unexpected ${0##*/} invocation" >> "$NATIVE_FORBIDDEN_CALLS"
exit 99
BASH
chmod +x "$fixture/no-keychain/security"
ln -s security "$fixture/no-keychain/xcrun"
ln -s security "$fixture/no-keychain/spctl"
export PATH="$fixture/no-keychain:$PATH" NATIVE_FORBIDDEN_CALLS="$fixture/forbidden"
hash -r

commit=1234567890123456789012345678901234567890
"$scripts/macos-sign-notarize.sh" --identity - --skip-notarize --commit "$commit" --dist "$fixture/dist" "$binary" > "$fixture/result"
app="$fixture/build output/Alfonso.app"
program="$app/Contents/MacOS/alfonso-desktop"
helper="$app/Contents/Helpers/alfonso-desktop-pdf"
drag="$app/Contents/Helpers/alfonso-desktop-drag"
codesign --verify --deep --strict "$app"
codesign --verify --strict "$app"
[[ ! -e "$fixture/dist" ]]
[[ "$(tail -n 1 "$fixture/result")" == 'macOS signing: ad hoc; signature checks passed, notarization skipped.' ]]
grep -Eq '^Version: [0-9]+\.[0-9]+\.[0-9]+$' "$fixture/result"
grep -Fxq "Commit: $commit" "$fixture/result"
grep -Eq '^CDHash: [[:xdigit:]]{40}$' "$fixture/result"
digest=$(shasum -a 256 < "$program")
grep -Fxq "Signed program SHA-256: ${digest%% *}" "$fixture/result"

# The PDF reader has its own identifier and no entitlements, and it was signed
# before the app: the app's seal records the reader's final signature.
helper_details=$(codesign -dv --verbose=4 "$helper" 2>&1)
grep -Fxq 'Identifier=io.cortexkit.alfonso.desktop.pdf-renderer' <<< "$helper_details"
[[ -z "$(codesign -d --entitlements :- "$helper" 2>/dev/null)" ]]
sealed=$(python3 -c '
import plistlib, sys
print(plistlib.load(open(sys.argv[1], "rb"))["files2"]["Helpers/alfonso-desktop-pdf"]["cdhash"].hex())
' "$app/Contents/_CodeSignature/CodeResources")
[[ "CDHash=$sealed" == "$(grep '^CDHash=' <<< "$helper_details")" ]]

drag_details=$(codesign -dv --verbose=4 "$drag" 2>&1)
grep -Fxq 'Identifier=io.cortexkit.alfonso.desktop.drag-carrier' <<< "$drag_details"
[[ -z "$(codesign -d --entitlements :- "$drag" 2>/dev/null)" ]]
sealed=$(python3 -c '
import plistlib, sys
print(plistlib.load(open(sys.argv[1], "rb"))["files2"]["Helpers/alfonso-desktop-drag"]["cdhash"].hex())
' "$app/Contents/_CodeSignature/CodeResources")
[[ "CDHash=$sealed" == "$(grep '^CDHash=' <<< "$drag_details")" ]]

# So has the Dock plug-in, and its pictures lie under its seal.
dock_plug_in="$app/Contents/PlugIns/AlfonsoDockTile.docktileplugin"
dock_details=$(codesign -dv --verbose=4 "$dock_plug_in" 2>&1)
grep -Fxq 'Identifier=io.cortexkit.alfonso.desktop.dock-tile' <<< "$dock_details"
sealed=$(python3 -c '
import plistlib, sys
print(plistlib.load(open(sys.argv[1], "rb"))["files2"]["PlugIns/AlfonsoDockTile.docktileplugin"]["cdhash"].hex())
' "$app/Contents/_CodeSignature/CodeResources")
[[ "CDHash=$sealed" == "$(grep '^CDHash=' <<< "$dock_details")" ]]

bash "$scripts/package-unix-archives.sh" darwin "$arch" "$fixture/build output" "$fixture/rehearsal"
archive="alfonso-desktop-darwin-$arch.zip"
(cd "$fixture/rehearsal" && shasum -a 256 -c "$archive.sha256")
python3 "$scripts/check-macos-binary.py" --libraries "$archive" "$app"
[[ "$(unzip -Z1 "$fixture/rehearsal/$archive")" == *Alfonso.app/Contents/MacOS/alfonso-desktop* ]]
[[ "$(unzip -Z1 "$fixture/rehearsal/$archive")" == *Alfonso.app/Contents/Helpers/alfonso-desktop-pdf* ]]
[[ "$(unzip -Z1 "$fixture/rehearsal/$archive")" == *Alfonso.app/Contents/Helpers/alfonso-desktop-drag* ]]
[[ "$(unzip -Z1 "$fixture/rehearsal/$archive")" == *Alfonso.app/Contents/PlugIns/AlfonsoDockTile.docktileplugin/Contents/MacOS/AlfonsoDockTile* ]]
unzip -p "$fixture/rehearsal/$archive" Alfonso.app/Contents/Resources/THIRD-PARTY-NOTICES.md |
    cmp - "$fixture/build output/THIRD-PARTY-NOTICES.md"
echo 'Passed: ad hoc signing, release facts, skip and rehearsal archive'

# Alfonso Setup carries a ck that was signed before, elsewhere and under its
# own identifier. Packing it must change neither its bytes nor its signature.
mkdir "$fixture/setup ck"
ck="$fixture/setup ck/ck"
ck_notices="$fixture/setup ck/ck-THIRD-PARTY-NOTICES.md"
printf 'ck license texts fixture\n' > "$ck_notices"
cc -arch "$cpu" -x c -o "$ck" - <<'C'
int main(void) { return 2; }
C
codesign --force --sign - --options runtime --identifier io.cortexkit.test-ck "$ck"
ck_digest=$(shasum -a 256 < "$ck")
ck_signature=$(codesign -dv --verbose=4 "$ck" 2>&1 | grep -E '^(Identifier|CDHash|CodeDirectory|Signature)')
setup_binary="$fixture/build output/alfonso-setup"
cp "$binary" "$setup_binary"
if "$scripts/macos-sign-notarize.sh" --identity - --skip-notarize --commit "$commit" --dist "$fixture/dist" \
    --setup-ck "$ck" "$setup_binary" > /dev/null 2> "$fixture/error"; then
    echo 'Accepted two bundles with the same main executable UUID' >&2
    exit 1
fi
if ! grep -Fq 'Alfonso and Alfonso Setup share a build UUID' "$fixture/error"; then
    printf 'Unexpected result from signing the duplicate fixture: %s\n' "$(<"$fixture/error")" >&2
    exit 1
fi
cc -arch "$cpu" -x c -o "$setup_binary" - <<'C'
int main(void) { return 3; }
C
"$scripts/macos-sign-notarize.sh" --identity - --skip-notarize --commit "$commit" --dist "$fixture/dist" \
    --setup-ck "$ck" "$setup_binary" > "$fixture/setup result"
setup_app="$fixture/build output/Alfonso Setup.app"
codesign --verify --deep --strict "$setup_app"
setup_details=$(codesign -dv --verbose=4 "$setup_app" 2>&1)
grep -Fxq 'Identifier=io.cortexkit.alfonso.setup' <<< "$setup_details"
[[ ! -e "$setup_app/Contents/embedded.provisionprofile" ]]
bash "$scripts/package-unix-archives.sh" darwin "$arch" "$fixture/build output" "$fixture/rehearsal" "$ck"
archive="alfonso-setup-darwin-$arch.zip"
(cd "$fixture/rehearsal" && shasum -a 256 -c "$archive.sha256")
python3 "$scripts/check-macos-binary.py" --libraries "$archive" "$setup_app"
ditto -x -k "$fixture/rehearsal/$archive" "$fixture/unpacked"
packed="$fixture/unpacked/Alfonso Setup.app/Contents/Helpers/ck"
[[ "$(ls "$fixture/unpacked")" == 'Alfonso Setup.app' && "$(ls "${packed%/*}")" == ck && -x "$packed" ]]
[[ "$(shasum -a 256 < "$packed")" == "$ck_digest" && "$(shasum -a 256 < "$ck")" == "$ck_digest" ]]
[[ "$(codesign -dv --verbose=4 "$packed" 2>&1 | grep -E '^(Identifier|CDHash|CodeDirectory|Signature)')" == "$ck_signature" ]]
codesign --verify --deep --strict "$fixture/unpacked/Alfonso Setup.app"
status=0
"$packed" || status=$?
[[ "$status" == 2 ]]
# The license texts of the program and of ck are inside, under the seal.
resources="$fixture/unpacked/Alfonso Setup.app/Contents/Resources"
cmp "$resources/THIRD-PARTY-NOTICES.md" "$fixture/build output/THIRD-PARTY-NOTICES.md"
cmp "$resources/ck-THIRD-PARTY-NOTICES.md" "$ck_notices"
printf 'changed after signing\n' >> "$resources/ck-THIRD-PARTY-NOTICES.md"
if codesign --verify --strict "$fixture/unpacked/Alfonso Setup.app" 2> /dev/null; then
    echo 'The seal of Alfonso Setup does not cover the license texts of its ck' >&2
    exit 1
fi
# The archive is refused when the bundle lacks either file.
refuse_setup_archive() {
    local missing="$setup_app/Contents/Resources/$1" message=$2
    mv "$missing" "$fixture/aside"
    if bash "$scripts/package-unix-archives.sh" darwin "$arch" "$fixture/build output" "$fixture/no-texts" "$ck" 2> "$fixture/error"; then
        echo "Packaged Alfonso Setup for macOS without $1" >&2
        exit 1
    fi
    grep -Fq "$message: $missing" "$fixture/error"
    [[ ! -e "$fixture/no-texts" ]]
    mv "$fixture/aside" "$missing"
}
refuse_setup_archive THIRD-PARTY-NOTICES.md 'Missing license texts'
refuse_setup_archive ck-THIRD-PARTY-NOTICES.md 'The bundle does not carry the license texts of its ck'
echo 'Passed: Alfonso Setup bundle and archive, its ck unchanged, the license texts of both'
# Without the texts of ck a tag build stops before signing anything, and a
# rehearsal goes on.
rm "$ck_notices"
if GITHUB_EVENT_NAME=push "$scripts/macos-sign-notarize.sh" --identity - --skip-notarize --commit "$commit" \
    --dist "$fixture/dist" --setup-ck "$ck" "$setup_binary" > /dev/null 2> "$fixture/error"; then
    echo 'A tag build made Alfonso Setup without the license texts of its ck' >&2
    exit 1
fi
grep -Fxq "A tag build of Alfonso Setup needs the license texts of its ck: $ck_notices" "$fixture/error"
"$scripts/macos-sign-notarize.sh" --identity - --skip-notarize --commit "$commit" --dist "$fixture/dist" \
    --setup-ck "$ck" "$setup_binary" > /dev/null 2> "$fixture/error"
grep -Fxq "Alfonso Setup is packed without the license texts of its ck: $ck_notices" "$fixture/error"
[[ ! -e "$setup_app/Contents/Resources/ck-THIRD-PARTY-NOTICES.md" ]]
bash "$scripts/package-unix-archives.sh" darwin "$arch" "$fixture/build output" "$fixture/rehearsal" "$ck"
[[ "$(unzip -Z1 "$fixture/rehearsal/$archive")" != *ck-THIRD-PARTY-NOTICES.md* ]]
echo 'Passed: Alfonso Setup without the license texts of its ck, refused on a tag build only'

# Development and review bundles give their helpers their own identifiers.
mkdir "$fixture/other builds"
cp "$binary" "$fixture/build output/alfonso-desktop-pdf" "$fixture/build output/alfonso-desktop-drag" \
    "$fixture/build output/libalfonso_dock_tile.dylib" "$fixture/other builds/"
for variant in development review; do
    if [[ "$variant" == review ]]; then
        "$scripts/../bundle.sh" --review "$fixture/other builds/alfonso-desktop" > /dev/null
        other="$fixture/other builds/Alfonso Review.app" identifier=dev.cortexkit.alfonso.review.pdf-renderer
    else
        "$scripts/../bundle.sh" "$fixture/other builds/alfonso-desktop" > /dev/null
        other="$fixture/other builds/Alfonso.app" identifier=dev.cortexkit.alfonso.pdf-renderer
    fi
    codesign --verify --deep --strict "$other"
    other_details=$(codesign -dv "$other/Contents/Helpers/alfonso-desktop-pdf" 2>&1)
    grep -Fxq "Identifier=$identifier" <<< "$other_details"
    other_details=$(codesign -dv "$other/Contents/Helpers/alfonso-desktop-drag" 2>&1)
    grep -Fxq "Identifier=${identifier%.pdf-renderer}.drag-carrier" <<< "$other_details"
done
echo 'Passed: development and review helper identifiers'

source "$scripts/macos-sign-notarize.sh"
expect_failure() {
    local message=$1 output
    if output=$(verify_signature "$app" - "$scripts" 2>&1) || [[ "$output" != *"$message"* ]]; then
        printf 'Expected refusal: %s\nGot: %s\n' "$message" "$output" >&2
        exit 1
    fi
    printf 'Rejected: %s\n' "$message"
}

# Sign the PDF reader with the given options, then seal the app around it as
# bundle.sh does, so only the reader's own signature is wrong.
reseal_with_reader() {
    codesign --force --sign - "$@" "$helper"
    codesign --force --sign - --options runtime --identifier io.cortexkit.alfonso.desktop --entitlements "$scripts/../entitlements.plist" "$app"
}
reseal_with_reader --options 0 --identifier io.cortexkit.alfonso.desktop.pdf-renderer
expect_failure 'The PDF reader signature does not enable hardened runtime'
reseal_with_reader --options runtime --identifier io.cortexkit.alfonso.desktop
expect_failure 'The PDF reader signature must identify io.cortexkit.alfonso.desktop.pdf-renderer'
reseal_with_reader --options runtime --identifier io.cortexkit.alfonso.desktop.pdf-renderer \
    --entitlements "$scripts/../entitlements.plist"
expect_failure 'The PDF reader must claim no entitlements'
reseal_with_reader --options runtime --identifier io.cortexkit.alfonso.desktop.pdf-renderer
verify_signature "$app" - "$scripts" > /dev/null
cp -p "$helper" "$fixture/signed reader"

codesign --force --sign - --options runtime --identifier io.cortexkit.alfonso.desktop "$drag"
codesign --force --sign - --options runtime --identifier io.cortexkit.alfonso.desktop --entitlements "$scripts/../entitlements.plist" "$app"
expect_failure 'The drag carrier signature must identify io.cortexkit.alfonso.desktop.drag-carrier'
codesign --force --sign - --options runtime --identifier io.cortexkit.alfonso.desktop.drag-carrier "$drag"
codesign --force --sign - --options runtime --identifier io.cortexkit.alfonso.desktop --entitlements "$scripts/../entitlements.plist" "$app"
verify_signature "$app" - "$scripts" > /dev/null

# The app's seal fails on a reader that is altered or gone.
expect_broken_reader() {
    if codesign --verify "$@" "$app" 2>/dev/null; then
        echo "codesign --verify $* accepted a bundle whose PDF reader was altered or removed" >&2
        exit 1
    fi
    expect_failure 'Bundle signature verification failed'
    cp -p "$fixture/signed reader" "$helper"
    codesign --verify --deep --strict "$app"
}
printf 'alter the sealed PDF reader' >> "$helper"
expect_broken_reader --strict
# A changed byte inside the reader's code leaves its signature, and the app's
# record of that signature, as they were: only a deep check, which the release
# script makes, hashes the reader's pages again.
text_offset=$(otool -l "$helper" | awk '$1 == "sectname" { code = $2 == "__text" } code && $1 == "offset" { print $2; code = 0 }')
python3 - "$helper" "$text_offset" <<'PY'
from pathlib import Path
import sys

reader = Path(sys.argv[1])
code = bytearray(reader.read_bytes())
offset = int(sys.argv[2])
assert 0 < offset < len(code)
code[offset] ^= 1
reader.write_bytes(bytes(code))
PY
expect_broken_reader --deep --strict
rm "$helper"
expect_broken_reader --strict
echo 'Passed: PDF reader signature checks, altered and missing reader'

# The seal covers a picture of the Dock plug-in, and no archive goes out
# without the plug-in.
printf 'changed after signing\n' >> "$dock_plug_in/Contents/Resources/night.icns"
expect_failure 'Bundle signature verification failed'
cp "$scripts/../../assets/icon/macos/colors/night.icns" "$dock_plug_in/Contents/Resources/night.icns"
verify_signature "$app" - "$scripts" > /dev/null
mv "$dock_plug_in" "$fixture/plug-in aside"
if bash "$scripts/package-unix-archives.sh" darwin "$arch" "$fixture/build output" "$fixture/no-plug-in" 2> "$fixture/error"; then
    echo 'Packaged a macOS archive without its Dock plug-in' >&2
    exit 1
fi
grep -Fq "The release bundle lacks its Dock plug-in: $app" "$fixture/error"
[[ ! -e "$fixture/no-plug-in" ]]
mv "$fixture/plug-in aside" "$dock_plug_in"
verify_signature "$app" - "$scripts" > /dev/null
echo 'Passed: altered and missing Dock plug-in'

notices="$app/Contents/Resources/THIRD-PARTY-NOTICES.md"
printf 'changed after signing\n' >> "$notices"
expect_failure 'Bundle signature verification failed'
rm "$notices"
expect_failure 'Bundle signature verification failed'
if bash "$scripts/package-unix-archives.sh" darwin "$arch" "$fixture/build output" "$fixture/no-notices" 2> "$fixture/error"; then
    echo 'Packaged a macOS archive without its license texts' >&2
    exit 1
fi
grep -Fq "Missing license texts: $notices" "$fixture/error"
[[ ! -e "$fixture/no-notices" ]]
cp "$fixture/build output/THIRD-PARTY-NOTICES.md" "$notices"
verify_signature "$app" - "$scripts" > /dev/null
echo 'Passed: altered and missing license texts'

codesign --force --sign - --options 0 --identifier io.cortexkit.alfonso.desktop --entitlements "$scripts/../entitlements.plist" "$app"
expect_failure 'does not enable hardened runtime'
codesign --force --sign - --options runtime --identifier io.cortexkit.alfonso.wrong --entitlements "$scripts/../entitlements.plist" "$app"
expect_failure 'must both identify io.cortexkit.alfonso.desktop'
printf 'alter the sealed executable' >> "$program"
expect_failure 'Bundle signature verification failed'
[[ ! -e "$NATIVE_FORBIDDEN_CALLS" ]]
printf 'Native macOS release checks passed (%s s)\n' "$((SECONDS - started))"

#!/usr/bin/env bash
# Verify and start the finished Intel artifact, never a build from this runner.
set -euo pipefail
[[ $# == 2 ]] || { echo "Usage: $0 ARCHIVE_DIRECTORY LOG_FILE" >&2; exit 2; }
scripts=$(cd "$(dirname "$0")" && pwd)
source "$scripts/check-macos-package.sh"
dist=$(cd "$1" && pwd)
exec > >(tee "$2") 2>&1
[[ $(uname -sm) == 'Darwin x86_64' && $(sysctl -n hw.optional.arm64 2>/dev/null || true) != 1 ]] || {
    echo 'The Intel package must start on an Intel Mac, not under Rosetta.' >&2
    exit 1
}
work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/alfonso-intel.XXXXXX")
cleanup() {
    local log="$work/home/Library/Logs/Alfonso/io.cortexkit.alfonso.desktop.log"
    if [[ -f "$log" ]]; then
        printf '\nAlfonso application log:\n'
        cat "$log"
    fi
    rm -rf -- "$work"
}
trap cleanup EXIT
mkdir "$work/home"

version=
assess=false
if [[ "$GITHUB_EVENT_NAME" == push ]]; then
    version=${GITHUB_REF_NAME#release/v}
    assess=true
fi
check_package() {
    local name=$2 archive="alfonso-$1-darwin-x64.zip" version_line label expected
    check_macos_package "$dist" "$work" "$archive" "$name" "$version" "$assess"
    local app="$work/$name.app"
    local actual_version
    actual_version=$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$app/Contents/Info.plist")
    label=$actual_version
    if [[ "$GITHUB_EVENT_NAME" != push ]]; then
        label="$label-rehearsal.$GITHUB_RUN_NUMBER"
        [[ $(/usr/libexec/PlistBuddy -c 'Print CortexKitBuildLabel' "$app/Contents/Info.plist") == "$label" ]]
    fi
    expected="$name $actual_version ($label)"
    version_line=$(HOME="$work/home" "$app/Contents/MacOS/alfonso-desktop" --version)
    printf '%s\n' "$version_line"
    [[ "$version_line" == "$expected" ]] || { echo "Expected $expected" >&2; return 1; }
}

check_package desktop Alfonso
case $(<"$dist/setup-availability-darwin-x64.txt") in
    true) check_package setup 'Alfonso Setup' ;;
    false)
        [[ ! -e "$dist/alfonso-setup-darwin-x64.zip" && ! -e "$dist/alfonso-setup-darwin-x64.zip.sha256" &&
            ! -e "$dist/setup-ck-darwin-x64.txt" ]] || {
            echo 'Unexpected Intel Setup archive: the signed index had no Intel ck.' >&2
            exit 1
        }
        ;;
    *) echo 'Missing or invalid Intel Setup availability decision.' >&2; exit 1 ;;
esac

app="$work/Alfonso.app"
cd "$scripts/../.."
cargo run --locked -p alfonso-pdf-client --example packaged_renderer -- "$app/Contents/Helpers/alfonso-desktop-pdf"

python3 -u "$scripts/check-macos-window.py" "$app/Contents/MacOS/alfonso-desktop" "$work" "$work/home"

#!/usr/bin/env bash
# Verify and start the finished Intel artifact, never a build from this runner.
set -euo pipefail
[[ $# == 2 ]] || { echo "Usage: $0 ARCHIVE_DIRECTORY LOG_FILE" >&2; exit 2; }
scripts=$(cd "$(dirname "$0")" && pwd)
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
if [[ "$GITHUB_EVENT_NAME" == push ]]; then version=${GITHUB_REF_NAME#release/v}; fi
check_package() {
    local name=$2 archive="alfonso-$1-darwin-x64.zip" version_line label expected
    echo "Checking $archive"
    (cd "$dist" && shasum -a 256 "$archive" | cmp - "$archive.sha256")
    ditto -x -k "$dist/$archive" "$work"
    local app="$work/$name.app"
    python3 "$scripts/check-macos-binary.py" --libraries "$archive" "$app" "$version"
    codesign --verify --strict --deep "$app"
    if [[ "$GITHUB_EVENT_NAME" == push ]]; then spctl --assess --type execute -vv "$app"; fi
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

# Use the window server's owner PID and window layer, not the name of an app
# that might already be open. It doesn't need to read the window's pixels.
cat > "$work/window.swift" <<'SWIFT'
import CoreGraphics
import Foundation

let pid = Int(CommandLine.arguments[1])!
let info = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
let windows = info as? [[String: Any]] ?? []
let visible = windows.contains {
    $0[kCGWindowOwnerPID as String] as? Int == pid && $0[kCGWindowLayer as String] as? Int == 0
}
exit(visible ? 0 : 1)
SWIFT
swiftc "$work/window.swift" -o "$work/has-window"

python3 -u - "$app/Contents/MacOS/alfonso-desktop" "$work" <<'PY'
import os
import subprocess
import sys
from pathlib import Path

binary, work_dir = sys.argv[1:]
work = Path(work_dir)
app = subprocess.Popen([binary], env={**os.environ, 'HOME': str(work / 'home')})
try:
    print(f'Started Alfonso as PID {app.pid}; waiting 20 seconds for its window.')
    try:
        status = app.wait(timeout=20)
    except subprocess.TimeoutExpired:
        if subprocess.run([work / 'has-window', str(app.pid)], timeout=10).returncode or app.poll() is not None:
            sys.exit('Alfonso has no visible window after 20 seconds')
        print(f'Alfonso PID {app.pid} is alive and has a visible window.')
    else:
        sys.exit(f'Alfonso exited with status {status} before 20 seconds')
finally:
    if app.poll() is None:
        app.terminate()
        try:
            app.wait(timeout=5)
        except subprocess.TimeoutExpired:
            app.kill()
            app.wait()
PY

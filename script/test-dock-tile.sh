#!/usr/bin/env bash
# Builds the plug-in that shows the picked icon color in the macOS Dock,
# bundles it as script/bundle.sh does, once as a development build and once as
# a release, signed ad hoc, and loads both in one program, as the Dock does:
#
#   script/test-dock-tile.sh [path/to/alfonso-desktop]
#
# The program (crates/dock-tile/examples/host.rs) checks what the plug-in puts
# on a tile. With a built app, whose PDF reader and plug-in lie beside it, the
# development bundle is made of that app. Otherwise small programs stand in
# for the app and its PDF reader, which this test doesn't start.
# Keep this test compatible with macOS's Bash 3.2.
set -euo pipefail

if [[ "$(uname -s)" != Darwin ]]; then
    echo 'test-dock-tile.sh: skipped: needs macOS'
    exit 0
fi
app=${1:-}
[[ -z "$app" || "$app" == /* ]] || app="$PWD/$app"
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

cargo build --locked -p alfonso-dock-tile --lib --example host
target=$(cargo metadata --locked --format-version 1 --no-deps |
    python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')
mkdir "$work/development" "$work/release"
for kind in development release; do
    for program in alfonso-desktop alfonso-desktop-pdf alfonso-desktop-drag; do
        cc -x c -o "$work/$kind/$program" - <<'C'
int main(void) { return 0; }
C
    done
    cp "$target/debug/libalfonso_dock_tile.dylib" "$work/$kind/"
done
printf 'license texts fixture\n' > "$work/release/THIRD-PARTY-NOTICES.md"
if [[ -n "$app" ]]; then
    cp "$app" "$(dirname "$app")/alfonso-desktop-pdf" "$(dirname "$app")/alfonso-desktop-drag" \
        "$(dirname "$app")/libalfonso_dock_tile.dylib" "$work/development/"
fi
script/bundle.sh "$work/development/alfonso-desktop" > /dev/null
script/bundle.sh --release-id "$work/release/alfonso-desktop" > /dev/null
for kind in development release; do
    codesign --verify --deep --strict --verbose=2 "$work/$kind/Alfonso.app"
    codesign -dv "$work/$kind/Alfonso.app/Contents/PlugIns/AlfonsoDockTile.docktileplugin" 2>&1 | grep '^Identifier='
done
"$target/debug/examples/host" "$work/development/Alfonso.app" "$work/release/Alfonso.app"
# Reading the pick and the pictures leaves the bundles as they were signed.
for kind in development release; do
    codesign --verify --deep --strict "$work/$kind/Alfonso.app"
done

#!/usr/bin/env bash
# Package one release asset and its digest using the published basename.
# With --setup, package the first-install download instead of the app update.
set -euo pipefail

if [[ $# != 4 && $# != 5 ]] || [[ $# == 5 && "$5" != --setup ]]; then
    echo "Usage: $0 <darwin|linux> <arm64|x64> <source-dir> <dist-dir> [--setup]" >&2
    exit 2
fi
os=$1 arch=$2 source=$3 dist=$4 setup=${5:-}
if [[ -n "$setup" ]]; then
    product=alfonso-setup
else
    product=alfonso-desktop
fi
archive="$product-$os-$arch.zip"
# The license texts of everything in the archive, which every download carries.
notices=THIRD-PARTY-NOTICES.md
# The picture a Linux menu entry shows. `ck` copies it to a place outside the
# app, so that an update leaves an icon the person picked alone.
picture="$(cd -- "$(dirname -- "$0")/../.." && pwd)/assets/icon/linux/alfonso-512.png"

case "$os-$arch" in
    linux-arm64|linux-x64)
        if [[ -n "$setup" ]]; then
            # Setup also reads the desktop's appearance and text size.
            files=("$source/alfonso-desktop" "$source/alfonso-desktop-bus")
        else
            files=("$source/alfonso-desktop" "$source/alfonso-launcher" "$source/alfonso-desktop-bus" "$source/alfonso-desktop-page-view" "$source/alfonso-desktop-pdf")
        fi
        for binary in "${files[@]}"; do
            if [[ ! -f "$binary" || ! -x "$binary" ]]; then
                echo "Missing release executable: $binary" >&2
                exit 1
            fi
        done
        if [[ ! -s "$source/$notices" ]]; then
            echo "Missing license texts: $source/$notices" >&2
            exit 1
        fi
        staging=$(mktemp -d "${TMPDIR:-/tmp}/$product.XXXXXXXX")
        trap 'rm -rf -- "$staging"' EXIT
        if [[ -n "$setup" ]]; then
            # The program's own name tells it that it is the setup program
            # (`is_setup_program` in crates/wire/src/instance.rs).
            cp -- "$source/alfonso-desktop" "$staging/alfonso-setup"
            chmod 0755 "$staging/alfonso-setup"
            files=("$staging/alfonso-setup" "$source/alfonso-desktop-bus")
        else
            cp -- "$picture" "$staging/alfonso.png"
            chmod 0644 "$staging/alfonso.png"
            files+=("$staging/alfonso.png")
        fi
        files+=("$source/$notices")
        ;;
    darwin-arm64|darwin-x64)
        if [[ -n "$setup" ]]; then
            app="$source/Alfonso Setup.app"
        else
            app="$source/Alfonso.app"
        fi
        if [[ ! -x "$app/Contents/MacOS/alfonso-desktop" || ! -f "$app/Contents/Info.plist" ]]; then
            echo "Missing or incomplete release bundle: $app" >&2
            exit 1
        fi
        if [[ -z "$setup" && ! -x "$app/Contents/Helpers/alfonso-desktop-pdf" ]]; then
            echo "Missing or incomplete release bundle: $app" >&2
            exit 1
        fi
        if [[ -z "$setup" && ! -x "$app/Contents/Helpers/alfonso-desktop-drag" ]]; then
            echo "The release bundle lacks its drag carrier: $app" >&2
            exit 1
        fi
        # Without its Dock plug-in the app would lose the picked icon color
        # each time it is closed.
        if [[ -z "$setup" &&
            ! -f "$app/Contents/PlugIns/AlfonsoDockTile.docktileplugin/Contents/MacOS/AlfonsoDockTile" ]]; then
            echo "The release bundle lacks its Dock plug-in: $app" >&2
            exit 1
        fi
        if [[ ! -s "$app/Contents/Resources/$notices" ]]; then
            echo "Missing license texts: $app/Contents/Resources/$notices" >&2
            exit 1
        fi
        python3 "$(dirname "$0")/check-macos-binary.py" "$archive" "$app" "${ALFONSO_RELEASE_VERSION:-}"
        ;;
    *)
        echo "Unsupported release target: $os-$arch" >&2
        exit 2
        ;;
esac

mkdir -p "$dist"
rm -f "$dist/$archive" "$dist/$archive.sha256"
if [[ "$os" == darwin ]]; then
    ditto -c -k --keepParent "$app" "$dist/$archive"
else
    zip -q -j "$dist/$archive" "${files[@]}"
fi
# Use the published basename, not a path local to the runner.
(cd "$dist" && shasum -a 256 "$archive" > "$archive.sha256")

#!/usr/bin/env bash
# Package one release asset and its digest using the published basename.
# With a CK program that script/first-install/take-ck.py verified, package
# Alfonso Setup instead: the program a person downloads first to set
# CortexKit up, which is the app under another name with CK beside it. CK's
# license texts come from beside it, where take-ck.py wrote them. Without them
# a tag build stops, and any other build says so and goes on.
set -euo pipefail

if [[ $# != 4 && $# != 5 ]] || [[ $# == 5 && -z "$5" ]]; then
    echo "Usage: $0 <darwin|linux> <arm64|x64> <source-dir> <dist-dir> [setup-ck]" >&2
    exit 2
fi
os=$1 arch=$2 source=$3 dist=$4 setup_ck=${5:-}
if [[ -n "$setup_ck" ]]; then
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
ck_notices=
if [[ -n "$setup_ck" ]]; then
    ck_notices="$(dirname "$setup_ck")/ck-$notices"
    if [[ ! -f "$ck_notices" || ! -s "$ck_notices" ]]; then
        if [[ "${GITHUB_EVENT_NAME:-}" == push ]]; then
            echo "A tag build of Alfonso Setup needs the license texts of its ck: $ck_notices" >&2
            exit 1
        fi
        # On macOS script/bundle.sh has said so already.
        if [[ "$os" != darwin ]]; then
            echo "Alfonso Setup is packed without the license texts of its ck: $ck_notices" >&2
        fi
        ck_notices=
    fi
fi

case "$os-$arch" in
    linux-arm64|linux-x64)
        if [[ -n "$setup_ck" ]]; then
            # Setup also reads the desktop's appearance and text size.
            files=("$source/alfonso-desktop" "$source/alfonso-desktop-bus" "$setup_ck")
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
        if [[ -n "$setup_ck" ]]; then
            # The program's own name tells it that it is the setup program
            # (`is_setup_program` in crates/wire/src/instance.rs), and it
            # runs the file called `ck` beside it.
            cp -- "$source/alfonso-desktop" "$staging/alfonso-setup"
            cp -- "$setup_ck" "$staging/ck"
            chmod 0755 "$staging/alfonso-setup" "$staging/ck"
            files=("$staging/alfonso-setup" "$source/alfonso-desktop-bus" "$staging/ck")
            if [[ -n "$ck_notices" ]]; then files+=("$ck_notices"); fi
        else
            cp -- "$picture" "$staging/alfonso.png"
            chmod 0644 "$staging/alfonso.png"
            files+=("$staging/alfonso.png")
        fi
        files+=("$source/$notices")
        ;;
    darwin-arm64|darwin-x64)
        if [[ -n "$setup_ck" ]]; then
            app="$source/Alfonso Setup.app"
            helper="$app/Contents/Helpers/ck"
        else
            app="$source/Alfonso.app"
            helper="$app/Contents/Helpers/alfonso-desktop-pdf"
        fi
        if [[ ! -x "$app/Contents/MacOS/alfonso-desktop" || ! -f "$app/Contents/Info.plist" ||
            ! -f "$helper" || ! -x "$helper" ]]; then
            echo "Missing or incomplete release bundle: $app" >&2
            exit 1
        fi
        if [[ -z "$setup_ck" && ! -x "$app/Contents/Helpers/alfonso-desktop-drag" ]]; then
            echo "The release bundle lacks its drag carrier: $app" >&2
            exit 1
        fi
        # Without its Dock plug-in the app would lose the picked icon color
        # each time it is closed.
        if [[ -z "$setup_ck" &&
            ! -f "$app/Contents/PlugIns/AlfonsoDockTile.docktileplugin/Contents/MacOS/AlfonsoDockTile" ]]; then
            echo "The release bundle lacks its Dock plug-in: $app" >&2
            exit 1
        fi
        if [[ -n "$setup_ck" ]] && ! cmp -s "$setup_ck" "$helper"; then
            echo "The bundled ck is not the one given: $helper" >&2
            exit 1
        fi
        if [[ ! -s "$app/Contents/Resources/$notices" ]]; then
            echo "Missing license texts: $app/Contents/Resources/$notices" >&2
            exit 1
        fi
        if [[ -n "$ck_notices" ]] && ! cmp -s "$ck_notices" "$app/Contents/Resources/ck-$notices"; then
            echo "The bundle does not carry the license texts of its ck: $app/Contents/Resources/ck-$notices" >&2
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

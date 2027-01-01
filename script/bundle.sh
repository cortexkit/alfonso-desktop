#!/usr/bin/env bash
# Wrap a built executable in an application bundle. macOS addresses
# notifications, and its accessibility tree, only to a bundle.
# Usage: script/bundle.sh [--review | --release-id | --setup CK] [--sign IDENTITY] [--keychain PATH] [--build-label LABEL] [--profile PATH] [--release | EXECUTABLE]
# With no argument, use this workspace's debug build; with --release, its
# release build. Builds nothing itself. Prints the bundled executable.
# The PDF reader `alfonso-desktop-pdf` must be built beside the executable:
# the bundle carries it in Contents/Helpers, where the app looks for it.
# The permission card's drag carrier, `alfonso-desktop-drag`, goes there too.
# So must the library of the Dock plug-in, `libalfonso_dock_tile.dylib`, which
# shows the picked icon color while the app is closed. The bundle carries it as
# Contents/PlugIns/AlfonsoDockTile.docktileplugin, with the colors' pictures.
# --sign names a code-signing identity (its name or SHA-1 hash); without it
# the bundle is signed ad hoc. The release identity can be scoped to a
# --keychain PATH, and a rehearsal can include a --build-label LABEL.
# --profile embeds a provisioning profile for passkeys in a development
# or release bundle signed with an identity, not an ad hoc or review build.
# --setup takes a copy prepared by script/release/mac-setup-program.py. If no
# explicit executable is given, it makes a fresh copy from the chosen build.
# Alfonso Setup has its own bundle identifier. The CK argument names the
# signed CortexKit command. It goes in Contents/Helpers instead of the PDF
# reader and keeps its original signature.
# It takes no Dock plug-in or provisioning profile.
# --release-id and --setup, for bundles people download, also need the license
# texts of everything inside, THIRD-PARTY-NOTICES.md, beside the executable; the
# release workflow writes it there. Development and review bundles include
# that file when supplied, so Settings can show the same Licenses page.
# CK's own texts, ck-THIRD-PARTY-NOTICES.md, come from beside CK.
# Without them a tag build stops, and any other build says so and goes on.
set -euo pipefail

usage() {
    echo 'Run script/bundle.sh [--review | --release-id | --setup CK] [--sign IDENTITY] [--keychain PATH] [--build-label LABEL] [--profile PATH] [--release | EXECUTABLE] on macOS.' >&2
    exit 2
}
if [[ "$(uname -s)" != Darwin ]]; then
    usage
fi

review=false
release_id=false
setup_ck=
identity=-
keychain=
build_label=
provisioning_profile=
args=()
while [[ "$#" -gt 0 ]]; do
    case "$1" in
        --review)
            [[ "$review" == false ]] || usage
            review=true
            ;;
        --release-id)
            [[ "$release_id" == false ]] || usage
            release_id=true
            ;;
        --setup)
            [[ "$#" -ge 2 && -n "$2" && -z "$setup_ck" ]] || usage
            setup_ck=$2
            shift
            ;;
        --sign)
            [[ "$#" -ge 2 && "$identity" == - ]] || usage
            identity=$2
            shift
            ;;
        --keychain)
            [[ "$#" -ge 2 && -n "$2" && -z "$keychain" ]] || usage
            keychain=$2
            shift
            ;;
        --build-label)
            [[ "$#" -ge 2 && -n "$2" && -z "$build_label" ]] || usage
            build_label=$2
            shift
            ;;
        --profile)
            [[ "$#" -ge 2 && -n "$2" && -z "$provisioning_profile" ]] || usage
            provisioning_profile=$2
            shift
            ;;
        *)
            args+=("$1")
            ;;
    esac
    shift
done
# The array expansion also works with Bash 3's nounset when the array is empty.
set -- ${args[@]+"${args[@]}"}
[[ "$#" -le 1 ]] || usage
if [[ -n "$setup_ck" ]]; then
    [[ "$release_id" == false && -z "$provisioning_profile" ]] || usage
fi
if [[ "$release_id" == true || -n "$setup_ck" ]]; then
    [[ "$review" == false ]] || usage
    [[ -z "$keychain" || "$identity" != - ]] || usage
else
    [[ -z "$keychain" && -z "$build_label" ]] || usage
fi
if [[ -n "$provisioning_profile" ]]; then
    if [[ ! -f "$provisioning_profile" ]]; then
        echo "No provisioning profile at $provisioning_profile" >&2
        exit 1
    fi
    if [[ "$review" == true || "$identity" == - ]]; then
        echo 'A provisioning profile requires --sign IDENTITY and cannot be used with --review.' >&2
        exit 2
    fi
fi

if [[ "$review" == true ]]; then
    bundle_id=dev.cortexkit.alfonso.review
    bundle_name='Alfonso Review'
elif [[ "$release_id" == true ]]; then
    bundle_id=io.cortexkit.alfonso.desktop
    bundle_name=Alfonso
elif [[ -n "$setup_ck" ]]; then
    # `is_setup_program` in crates/wire/src/instance.rs looks for this name.
    bundle_id=io.cortexkit.alfonso.setup
    bundle_name='Alfonso Setup'
else
    bundle_id=dev.cortexkit.alfonso
    bundle_name=Alfonso
fi

project=$(cd "$(dirname "$0")/.." && pwd)
metadata=$(cargo metadata --locked --manifest-path "$project/Cargo.toml" --format-version 1 --no-deps)
version=$(python3 -c 'import json, sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "alfonso-desktop"))' <<< "$metadata")
build_label_plist=
if [[ -n "$build_label" ]]; then
    rehearsal_run=${build_label##*.}
    [[ "$rehearsal_run" =~ ^[1-9][0-9]*$ && "$build_label" == "$version-rehearsal.$rehearsal_run" ]] || usage
    printf -v build_label_plist '  <key>CortexKitBuildLabel</key><string>%s</string>\n' "$build_label"
fi
if [[ "$#" == 1 && "$1" != --release ]]; then
    binary=$1
else
    target=$(python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])' <<< "$metadata")
    profile=debug
    [[ "$#" == 1 ]] && profile=release
    binary="$target/$profile/alfonso-desktop"
    if [[ -n "$setup_ck" ]]; then
        python3 "$project/script/release/mac-setup-program.py" "$binary" "$target/$profile/alfonso-setup"
        binary="$target/$profile/alfonso-setup"
    fi
fi
if [[ ! -f "$binary" || ! -x "$binary" ]]; then
    echo "No built executable at $binary" >&2
    exit 1
fi
if [[ -n "$setup_ck" ]]; then
    if [[ ! -f "$setup_ck" || ! -x "$setup_ck" ]]; then
        echo "No ck program at $setup_ck" >&2
        exit 1
    fi
    nested=$setup_ck
    nested_name=ck
else
    # The app reads PDF documents only through this separate program, so a
    # bundle without it could not show any PDF.
    nested="$(dirname "$binary")/alfonso-desktop-pdf"
    nested_name=alfonso-desktop-pdf
    if [[ ! -f "$nested" || ! -x "$nested" ]]; then
        echo "No built PDF reader at $nested" >&2
        exit 1
    fi
    drag_binary="$(dirname "$binary")/alfonso-desktop-drag"
    if [[ ! -f "$drag_binary" || ! -x "$drag_binary" ]]; then
        echo "No built drag carrier at $drag_binary" >&2
        exit 1
    fi
    dock_library="$(dirname "$binary")/libalfonso_dock_tile.dylib"
    if [[ ! -f "$dock_library" ]]; then
        echo "No built Dock plug-in at $dock_library" >&2
        exit 1
    fi
fi
notices="$(dirname "$binary")/THIRD-PARTY-NOTICES.md"
if [[ ( "$release_id" == true || -n "$setup_ck" ) && ! -s "$notices" ]]; then
    echo "No license texts at $notices" >&2
    exit 1
fi
ck_notices=
if [[ -n "$setup_ck" ]]; then
    ck_notices="$(dirname "$setup_ck")/ck-THIRD-PARTY-NOTICES.md"
    if [[ ! -f "$ck_notices" || ! -s "$ck_notices" ]]; then
        if [[ "${GITHUB_EVENT_NAME:-}" == push ]]; then
            echo "A tag build of Alfonso Setup needs the license texts of its ck: $ck_notices" >&2
            exit 1
        fi
        echo "Alfonso Setup is packed without the license texts of its ck: $ck_notices" >&2
        ck_notices=
    fi
fi

entitlements="$project/script/entitlements.plist"
if [[ -n "$provisioning_profile" ]]; then
    profile_dir=$(mktemp -d "${TMPDIR:-/tmp}/alfonso-profile.XXXXXXXX")
    trap 'rm -rf -- "$profile_dir"' EXIT
    cp -- "$provisioning_profile" "$profile_dir/embedded.provisionprofile"
    entitlements="$profile_dir/entitlements.plist"
    security cms -D -i "$profile_dir/embedded.provisionprofile" |
        python3 "$project/script/release/entitlements.py" --from-profile "$bundle_id" > "$entitlements"
fi

# When this bundle was made. Subconscious shows it when it asks the person
# whether to trust a development build, and says "unknown" without it.
built=$(date -u +%Y-%m-%dT%H:%M:%SZ)
app="$(cd "$(dirname "$binary")" && pwd)/$bundle_name.app"
program="$app/Contents/MacOS/alfonso-desktop"
helper="$app/Contents/Helpers/$nested_name"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers" "$app/Contents/Resources"
if [[ -n "$provisioning_profile" ]]; then
    # The profile is part of the bundle's seal, so it must be in place before signing.
    cp "$profile_dir/embedded.provisionprofile" "$app/Contents/embedded.provisionprofile"
else
    # The same output path may still hold an earlier profiled build.
    rm -f "$app/Contents/embedded.provisionprofile"
fi
cp "$binary" "$program"
# Remove the copy an earlier bundle left before copying the new one: copying
# over a signed program in place can leave macOS holding the old signature for
# the file, and it then refuses to start the new one.
rm -f -- "$helper"
cp "$nested" "$helper"
# The key in the app's Info.plist that names the Dock plug-in.
dock_plist=
if [[ -z "$setup_ck" ]]; then
    drag_helper="$app/Contents/Helpers/alfonso-desktop-drag"
    rm -f -- "$drag_helper"
    cp "$drag_binary" "$drag_helper"
    dock_plug_in="$app/Contents/PlugIns/AlfonsoDockTile.docktileplugin"
    # As with the program above, never copy over a signed library in place.
    rm -rf -- "$app/Contents/PlugIns"
    mkdir -p "$dock_plug_in/Contents/MacOS" "$dock_plug_in/Contents/Resources"
    cp "$dock_library" "$dock_plug_in/Contents/MacOS/AlfonsoDockTile"
    # The running app shows these pictures too, from here.
    cp "$project"/assets/icon/macos/colors/*.icns "$dock_plug_in/Contents/Resources/"
    # macOS may load the plug-ins of several apps into one process, which can't
    # hold two classes of one name, so each of our bundles names its own. The
    # library reads the name here as it is loaded.
    cat > "$dock_plug_in/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>AlfonsoDockTile</string>
  <key>CFBundleIdentifier</key><string>$bundle_id.dock-tile</string>
  <key>CFBundleName</key><string>Alfonso</string>
  <key>CFBundleDisplayName</key><string>Alfonso</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundlePackageType</key><string>BNDL</string>
  <key>NSPrincipalClass</key><string>AlfonsoDockTile_${bundle_id//./_}</string>
</dict>
</plist>
PLIST
    printf -v dock_plist '  <key>NSDockTilePlugIn</key><string>%s</string>\n' "${dock_plug_in##*/}"
fi
# macOS 26 and later take the layered icon from Assets.car by its name, light
# or dark; earlier systems take the .icns.
cp "$project/assets/icon/Alfonso.icns" "$project/assets/icon/macos/Assets.car" "$app/Contents/Resources/"
# The license texts must be in place before signing, which seals them. The same
# output path may still hold the ones of an earlier release bundle.
rm -f -- "$app/Contents/Resources/THIRD-PARTY-NOTICES.md" "$app/Contents/Resources/ck-THIRD-PARTY-NOTICES.md"
if [[ "$release_id" == true || -n "$setup_ck" || -s "$notices" ]]; then
    cp "$notices" "$app/Contents/Resources/THIRD-PARTY-NOTICES.md"
fi
if [[ -n "$ck_notices" ]]; then
    cp "$ck_notices" "$app/Contents/Resources/ck-THIRD-PARTY-NOTICES.md"
fi
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>alfonso-desktop</string>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
  <key>CFBundleName</key><string>$bundle_name</string>
  <key>CFBundleDisplayName</key><string>$bundle_name</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleIconFile</key><string>Alfonso.icns</string>
  <key>CFBundleIconName</key><string>Alfonso</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSLocalNetworkUsageDescription</key><string>Alfonso connects directly to your other computers on this network.</string>
  <key>NSMicrophoneUsageDescription</key><string>Alfonso uses the microphone when you record a voice message in a message box, to turn it into text.</string>
  <key>NSSpeechRecognitionUsageDescription</key><string>Alfonso turns your voice messages into text on this Mac.</string>
  <key>CortexKitBuildTime</key><string>$built</string>
${dock_plist}${build_label_plist}</dict>
</plist>
PLIST
# The executable carries the deployment target; the bundle adds no OS version restriction.
# The two usage strings are what macOS shows when it asks the person to let
# the app record a voice message and turn it into text; without them macOS
# ends the app at its first use of the microphone.
#
# Signed with the hardened runtime and the microphone entitlement, which the
# hardened runtime requires before the app can record a voice message. A
# profiled build also claims the app and team identifiers and the recovery
# passkey's associated domain, but no other grants from the profile.
# Subconscious requires the hardened runtime and checks the app identifier; the
# hardened runtime keeps another process from loading code into the app or
# reading its memory. It accepts an ad hoc signature or a signature from a
# code-signing identity. An identity keeps the keychain from asking again at
# every build: an ad hoc signature changes with each build, and a keychain item
# trusts the signature that created it. The cost of the hardened runtime is that
# `sample` and `footprint` can't read the running app without root.
#
# The PDF reader in Contents/Helpers is signed first: the app's signature seals
# the signatures of the programs nested in it, so they must be final before it
# is made. The PDF reader, drag carrier and Dock plug-in are signed by the
# same identity, keychain and timestamp choice, with the hardened runtime
# but with none of the app's entitlements. Each has its own identifier. The
# setup bundle's `ck` keeps the signature it was released with, which the
# bundle's own signature seals.
sign_args=(--sign "$identity" --force --options runtime --identifier "$bundle_id" --entitlements "$entitlements")
helper_sign_args=(--sign "$identity" --force --options runtime --identifier "$bundle_id.pdf-renderer")
drag_sign_args=(--sign "$identity" --force --options runtime --identifier "$bundle_id.drag-carrier")
dock_sign_args=(--sign "$identity" --force --options runtime --identifier "$bundle_id.dock-tile")
if [[ ( "$release_id" == true || -n "$setup_ck" ) && "$identity" != - ]]; then
    sign_args+=(--timestamp)
    helper_sign_args+=(--timestamp)
    drag_sign_args+=(--timestamp)
    dock_sign_args+=(--timestamp)
fi
if [[ -n "$keychain" ]]; then
    sign_args+=(--keychain "$keychain")
    helper_sign_args+=(--keychain "$keychain")
    drag_sign_args+=(--keychain "$keychain")
    dock_sign_args+=(--keychain "$keychain")
fi
if [[ -z "$setup_ck" ]]; then
    codesign "${helper_sign_args[@]}" "$helper" >&2
    codesign "${drag_sign_args[@]}" "$drag_helper" >&2
    codesign "${dock_sign_args[@]}" "$dock_plug_in" >&2
fi
codesign "${sign_args[@]}" "$app" >&2
if [[ -n "$setup_ck" ]] && ! cmp -s "$setup_ck" "$helper"; then
    echo "The bundled ck is not the one given: $helper" >&2
    exit 1
fi
printf '%s\n' "$program"

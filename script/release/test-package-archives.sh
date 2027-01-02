#!/usr/bin/env bash
set -euo pipefail

scripts=$(cd "$(dirname "$0")" && pwd)
# The release job prepares both platform-specific programs from one build.
python3 - "$scripts/../../.github/workflows/package-release.yml" <<'PY'
from pathlib import Path
import re
import sys

workflow = Path(sys.argv[1]).read_text()
steps = re.split(r'^      - ', workflow, flags=re.M)
toolchain = next(i for i, step in enumerate(steps) if step.startswith('uses: dtolnay/rust-toolchain@'))
intel, = [i for i, step in enumerate(steps) if 'run: rustup target add x86_64-apple-darwin' in step]
if intel <= toolchain or "if: inputs.platform == 'darwin-x64'" not in steps[intel]:
    sys.exit('Install the Intel standard library with the pinned Rust toolchain')
# A rehearsal-only step would leave a release without a distinct Mac installer.
copy, = [step for step in steps if 'python script/release/mac-setup-program.py' in step]
if not re.search(r"^\s*if: runner.os == 'macOS'$", copy, re.M):
    sys.exit('Prepare the Mac installer for release builds as well as rehearsals')
directory = 'target/${{ inputs.target }}/release/'
args = copy.split('python script/release/mac-setup-program.py', 1)[1].split('\n', 1)[1]
args = [line.strip() for line in args.splitlines() if line.startswith('          ')]
if args != [directory + 'alfonso-desktop', directory + 'alfonso-setup']:
    sys.exit('Prepare the Mac installer from the release executable for the same target')
if '--setup "$SOURCE/alfonso-setup"' not in workflow:
    sys.exit('Sign the Mac installer with its own executable')
upload, = [i for i, step in enumerate(steps) if 'id: upload-archives' in step]
for name in (
    'Check the license texts inside the finished archive',
    'Check the license texts inside the finished Alfonso Setup archive',
    'Verify the programs, members and embedded Windows license texts in the finished ZIPs',
):
    position, = [i for i, step in enumerate(steps) if step.startswith('name: ' + name + '\n')]
    if position <= upload:
        sys.exit(f'Wrong position relative to archive upload: {name}')
PY
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
cd "$fixture"
mkdir 'build output'
source='build output'
# Release builds are made under this umask, and an archive must carry its
# programs as mode 0755, so the fixtures are made under it too.
umask 022

# Three of the five ELF fixtures require different glibc symbols. The embedded fake
# requirement must not count: the floor comes from imports, not arbitrary text.
cc -shared -fPIC -x c -o "$source/alfonso-desktop" - <<'C'
#include <unistd.h>
const char *not_a_requirement = "GLIBC_99.99";
pid_t app(void) { return getpid(); }
C
cc -shared -fPIC -x c -o "$source/alfonso-desktop-page-view" - <<'C'
#define _GNU_SOURCE
#include <sys/mman.h>
int page_view(void) { return memfd_create("test", 0); }
C
cc -shared -fPIC -x c -o "$source/alfonso-desktop-pdf" - <<'C'
#include <sys/random.h>
ssize_t pdf_reader(void *buffer, size_t length) { return getrandom(buffer, length, 0); }
C
cp "$source/alfonso-desktop" "$source/alfonso-desktop-bus"
cp "$source/alfonso-desktop" "$source/alfonso-launcher"
linux_programs=(alfonso-desktop alfonso-launcher alfonso-desktop-bus alfonso-desktop-page-view alfonso-desktop-pdf)
notices=THIRD-PARTY-NOTICES.md
printf 'License texts fixture: caf\303\251\n' > "$source/$notices"

check_archive() {
    local archive=$1
    shift
    (cd dist && shasum -c "$archive.sha256")
    diff -u <(printf '%s\n' "$@" | sort) <(unzip -Z1 "dist/$archive" | sort)
    # The checksum file must use two spaces and the archive basename.
    diff -u <(cd dist && sha256sum "$archive") "dist/$archive.sha256"
}

for arch in x64 arm64; do
    archive="alfonso-desktop-linux-$arch.zip"
    bash "$scripts/package-unix-archives.sh" linux "$arch" "$source" dist
    check_archive "$archive" "${linux_programs[@]}" "$notices" alfonso.png
    # Every program sits at the archive's root as mode 0755, and the license
    # texts and the app's picture beside them as mode 0644.
    diff -u <(printf -- '%s\n' "${linux_programs[@]/#/-rwxr-xr-x }" "-rw-r--r-- $notices" '-rw-r--r-- alfonso.png' | sort) \
        <(unzip -Z "dist/$archive" | awk '$1 ~ /^-/ { print $1, $NF }' | sort)
    unzip -oq "dist/$archive" -d linux-check
    cmp "linux-check/$notices" "$source/$notices"
    cmp linux-check/alfonso.png "$scripts/../../assets/icon/linux/alfonso-512.png"
    for binary in "${linux_programs[@]}"; do
        [[ -x "linux-check/$binary" ]]
        cmp "linux-check/$binary" "$source/$binary"
    done
done

mkdir mock
check_setup() { python3 "$scripts/check-setup-archives.py" "$1" dist "$2" "$source/$notices"; }
for arch in x64 arm64; do
    archive="alfonso-setup-linux-$arch.zip"
    bash "$scripts/package-unix-archives.sh" linux "$arch" "$source" dist --setup
    check_archive "$archive" alfonso-setup alfonso-desktop-bus "$notices"
    check_setup "linux-$arch" "$source"
    diff -u <(printf -- '%s\n' '-rwxr-xr-x alfonso-setup' '-rwxr-xr-x alfonso-desktop-bus' "-rw-r--r-- $notices" | sort) \
        <(unzip -Z "dist/$archive" | awk '$1 ~ /^-/ { print $1, $NF }' | sort)
    unzip -oq "dist/$archive" -d linux-setup-check
    cmp linux-setup-check/alfonso-setup "$source/alfonso-desktop"
    cmp linux-setup-check/alfonso-desktop-bus "$source/alfonso-desktop-bus"
    cmp "linux-setup-check/$notices" "$source/$notices"
    # Packing Alfonso Setup leaves the regular archive beside it alone.
    diff -u <(printf '%s\n' "${linux_programs[@]}" "$notices" alfonso.png | sort) <(unzip -Z1 "dist/alfonso-desktop-linux-$arch.zip" | sort)
done
mv "$source/alfonso-desktop-bus" bus-aside
if bash "$scripts/package-unix-archives.sh" linux x64 "$source" incomplete --setup 2> error; then
    echo 'Packaged Alfonso Setup without its desktop bus helper' >&2
    exit 1
fi
grep -Fq 'Missing release executable: build output/alfonso-desktop-bus' error
mv bus-aside "$source/alfonso-desktop-bus"
[[ ! -e incomplete ]]
echo 'Passed: both Linux Setup ZIPs, identical programs and executable modes, missing bus helper refused'

[[ $(bash "$scripts/check-glibc.sh" "$source" 2> floor) == 2.27 ]]
grep -Fxq 'alfonso-desktop-pdf: highest required GLIBC_2.25' floor

# The PDF reader's requirement counts toward the floor: here only the reader
# needs GLIBC_2.27, and the floor falls when it doesn't.
mkdir 'reader floor'
cp "$source/alfonso-desktop" 'reader floor/alfonso-desktop'
cp "$source/alfonso-desktop" 'reader floor/alfonso-desktop-bus'
cp "$source/alfonso-desktop" 'reader floor/alfonso-launcher'
cp "$source/alfonso-desktop" 'reader floor/alfonso-desktop-page-view'
cp "$source/alfonso-desktop-page-view" 'reader floor/alfonso-desktop-pdf'
[[ $(bash "$scripts/check-glibc.sh" 'reader floor' 2> /dev/null) == 2.27 ]]
cp "$source/alfonso-desktop" 'reader floor/alfonso-desktop-pdf'
[[ $(bash "$scripts/check-glibc.sh" 'reader floor' 2> /dev/null) != 2.27 ]]

# A need above the newest version the programs may need stops the release. The
# function is newer than that version, so an older host can't make the fixture.
host_glibc=$(getconf GNU_LIBC_VERSION | awk '{ print $2 }')
if [[ $(printf '%s\n' "$host_glibc" 2.39 | sort -V | head -n 1) == 2.39 ]]; then
    printf 'int pidfd_getpid(int); int newer(void) { return pidfd_getpid(0); }\n' \
        | cc -shared -fPIC -x c -o 'reader floor/alfonso-desktop-pdf' -
    if bash "$scripts/check-glibc.sh" 'reader floor' > /dev/null 2> error; then
        echo 'Let a program through that needs a newer glibc than the app is offered on' >&2
        exit 1
    fi
    grep -Fxq 'GLIBC_2.39 is newer than GLIBC_2.34, the newest the programs may need' error
fi

mv "$source/alfonso-desktop-pdf" reader-aside
if bash "$scripts/package-unix-archives.sh" linux arm64 "$source" incomplete 2> error; then
    echo 'Packaged a Linux archive without its PDF reader' >&2
    exit 1
fi
grep -Fq 'Missing release executable: build output/alfonso-desktop-pdf' error
[[ ! -e incomplete ]]
if bash "$scripts/check-glibc.sh" "$source" 2> error; then
    echo 'Measured the glibc floor without the PDF reader' >&2
    exit 1
fi
grep -Fq 'alfonso-desktop-pdf: cannot read ELF version requirements: build output/alfonso-desktop-pdf' error
mv reader-aside "$source/alfonso-desktop-pdf"

# Without this program nobody could pick a file or a folder in the app.
mv "$source/alfonso-desktop-bus" bus-aside
if bash "$scripts/package-unix-archives.sh" linux arm64 "$source" incomplete 2> error; then
    echo 'Packaged a Linux archive without the program that reaches the desktop bus' >&2
    exit 1
fi
grep -Fq 'Missing release executable: build output/alfonso-desktop-bus' error
[[ ! -e incomplete ]]
mv bus-aside "$source/alfonso-desktop-bus"

# Without the launcher the applications menu could not say why Alfonso didn't
# open. What it needs of glibc counts toward the floor, too.
mv "$source/alfonso-launcher" launcher-aside
if bash "$scripts/package-unix-archives.sh" linux arm64 "$source" incomplete 2> error; then
    echo 'Packaged a Linux archive without its launcher' >&2
    exit 1
fi
grep -Fq 'Missing release executable: build output/alfonso-launcher' error
[[ ! -e incomplete ]]
if bash "$scripts/check-glibc.sh" "$source" 2> error; then
    echo 'Measured the glibc floor without the launcher' >&2
    exit 1
fi
grep -Fq 'alfonso-launcher: cannot read ELF version requirements: build output/alfonso-launcher' error
mv launcher-aside "$source/alfonso-launcher"

# An archive never goes out without the license texts, or with an empty file.
mv "$source/$notices" notices-aside
for state in missing empty; do
    if [[ "$state" == empty ]]; then : > "$source/$notices"; fi
    # The regular archive, then Alfonso Setup's.
    for setup in '' --setup; do
        if bash "$scripts/package-unix-archives.sh" linux arm64 "$source" incomplete ${setup:+"$setup"} 2> error; then
            echo "Packaged a Linux archive whose license texts are $state" >&2
            exit 1
        fi
        grep -Fq "Missing license texts: build output/$notices" error
        [[ ! -e incomplete ]]
    done
done
mv notices-aside "$source/$notices"

rm "$source/alfonso-desktop-page-view"
if bash "$scripts/package-unix-archives.sh" linux arm64 "$source" incomplete 2> error; then
    echo 'Packaged a Linux archive without its page viewer' >&2
    exit 1
fi
grep -Fq 'Missing release executable: build output/alfonso-desktop-page-view' error
[[ ! -e incomplete ]]
echo 'Passed: both Linux archive tuples, layout, executable mode, digests, glibc floor, missing viewer, missing PDF reader, missing bus helper, missing launcher, missing license texts'

# ditto supplies the ZIP container on a Mac. The architecture checks still
# read actual Mach-O header fields in these synthetic bundles.
cat > mock/ditto <<'BASH'
#!/usr/bin/env bash
set -euo pipefail
[[ "$#" == 5 && "$1 $2 $3" == '-c -k --keepParent' ]]
archive="$PWD/$5"
cd "${4%/*}"
zip -qr "$archive" "${4##*/}"
BASH
chmod +x mock/ditto
mac_package() { PATH="$fixture/mock:$PATH" bash "$scripts/package-unix-archives.sh" darwin "$@"; }
mac='build mac'
for arch in arm64 x64; do
    python3 - "$mac" "$arch" <<'PY'
import plistlib
import struct
import sys
from pathlib import Path

root, arch = Path(sys.argv[1]), sys.argv[2]
program = 'MacOS/alfonso-desktop'
reader = 'Helpers/alfonso-desktop-pdf'
drag = 'Helpers/alfonso-desktop-drag'
dock = 'PlugIns/AlfonsoDockTile.docktileplugin/Contents/MacOS/AlfonsoDockTile'
cpu = {'x64': 0x01000007, 'arm64': 0x0100000c}
for product, name, members in [('desktop', 'Alfonso', [program, reader, drag, dock]),
                               ('setup', 'Alfonso Setup', [program])]:
    contents = root / arch / (name + '.app') / 'Contents'
    for member in members:
        path = contents / member
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(struct.pack('<8I', 0xfeedfacf, cpu[arch], 0, 2, 0, 0, 0, 0))
        path.chmod(0o755)
    info = {'CFBundleExecutable': 'alfonso-desktop', 'CFBundleName': name,
            'CFBundleIdentifier': 'io.cortexkit.alfonso.' + product,
            'CFBundleShortVersionString': '1.2.3', 'CFBundleVersion': '1.2.3'}
    (contents / 'Info.plist').write_bytes(plistlib.dumps(info))
    (contents / 'Resources').mkdir()
    (contents / 'Resources/THIRD-PARTY-NOTICES.md').write_text('fixture license texts\n')
PY
    ALFONSO_RELEASE_VERSION=1.2.3 mac_package "$arch" "$mac/$arch" dist
    (cd dist && shasum -c "alfonso-desktop-darwin-$arch.zip.sha256")
    unzip -p "dist/alfonso-desktop-darwin-$arch.zip" Alfonso.app/Contents/Helpers/alfonso-desktop-drag |
        cmp - "$mac/$arch/Alfonso.app/Contents/Helpers/alfonso-desktop-drag"
    mac_package "$arch" "$mac/$arch" dist --setup
    (cd dist && shasum -c "alfonso-setup-darwin-$arch.zip.sha256")
    check_setup "darwin-$arch" "$mac/$arch"
done

helper="$mac/arm64/Alfonso.app/Contents/Helpers/alfonso-desktop-drag"
mv "$helper" drag-aside
if mac_package arm64 "$mac/arm64" incomplete 2> error; then
    echo 'Packaged a macOS archive without its drag carrier' >&2
    exit 1
fi
grep -Fq 'The release bundle lacks its drag carrier:' error
[[ ! -e incomplete ]]
mv drag-aside "$helper"

for arch in x64 arm64; do
    other=arm64
    [[ "$arch" != arm64 ]] || other=x64
    for member in MacOS/alfonso-desktop Helpers/alfonso-desktop-pdf Helpers/alfonso-desktop-drag \
        PlugIns/AlfonsoDockTile.docktileplugin/Contents/MacOS/AlfonsoDockTile; do
        program="$mac/$arch/Alfonso.app/Contents/$member"
        mv "$program" aside
        cp "$mac/$other/Alfonso.app/Contents/$member" "$program"
        if mac_package "$arch" "$mac/$arch" incomplete 2> error; then
            echo "Packaged a $other $member in a $arch bundle" >&2
            exit 1
        fi
        grep -Fq "$member is $other, not $arch" error
        mv aside "$program"
    done
done
if ALFONSO_RELEASE_VERSION=1.2.4 mac_package x64 "$mac/x64" incomplete 2> error; then
    echo 'Packaged a Mac bundle for a different version' >&2
    exit 1
fi
grep -Fq 'missing or different version' error
[[ ! -e incomplete ]]
echo 'Passed: both Mac app and Setup archives and checksums, incorrect version and mixed Mach-O architectures refused'

# Different load commands stand in for system, bundled and developer-installed
# libraries. Give the Dock plug-in an install name that is not a dependency.
cat > mock/otool <<'BASH'
#!/usr/bin/env bash
set -euo pipefail
binary=${2##*/}
case "$1" in
    -L)
        printf '%s:\n' "$2"
        if [[ "$binary" == AlfonsoDockTile ]]; then
            printf '\t@rpath/libalfonso_dock_tile.dylib (compatibility version 0.0.0, current version 0.0.0)\n'
        fi
        printf '\t/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1345.100.2)\n'
        printf '\t/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit (compatibility version 45.0.0, current version 2575.60.20)\n'
        if [[ "${MOCK_LINK_FILE:-}" == "$binary" ]]; then
            printf '\t%s (compatibility version 0.0.0, current version 0.0.0)\n' "$MOCK_LINK"
        fi
        ;;
    -l)
        if [[ "$binary" == AlfonsoDockTile ]]; then
            printf 'Load command 1\n          cmd LC_ID_DYLIB\n      cmdsize 56\n         name @rpath/libalfonso_dock_tile.dylib (offset 24)\n'
        fi
        if [[ "${MOCK_LINK_FILE:-}" == "$binary" && -n "${MOCK_RPATH:-}" ]]; then
            printf 'Load command 2\n          cmd LC_RPATH\n      cmdsize 56\n         path %s (offset 12)\n' "$MOCK_RPATH"
        fi
        ;;
    *) exit 97 ;;
esac
BASH
chmod +x mock/otool
intel_app="$mac/x64/Alfonso.app"
mkdir "$intel_app/Contents/Frameworks"
cp "$intel_app/Contents/MacOS/alfonso-desktop" "$intel_app/Contents/Frameworks/fixture.dylib"
mac_libraries() {
    PATH="$fixture/mock:$PATH" python3 "$scripts/check-macos-binary.py" --libraries \
        alfonso-desktop-darwin-x64.zip "$intel_app" 1.2.3
}
mac_libraries
MOCK_LINK_FILE=alfonso-desktop MOCK_LINK='@executable_path/../Frameworks/fixture.dylib' mac_libraries
MOCK_LINK_FILE=alfonso-desktop MOCK_LINK='@rpath/fixture.dylib' MOCK_RPATH='@loader_path/../Frameworks' mac_libraries
refuse_library() {
    if MOCK_LINK_FILE=$1 MOCK_LINK=$2 MOCK_RPATH=${3:-} mac_libraries 2> error; then
        echo "Accepted a non-system library for $1: $2" >&2
        exit 1
    fi
    grep -Fq "$1: library is neither from macOS nor inside the bundle: $2" error
}
refuse_library alfonso-desktop /usr/local/opt/zstd/lib/libzstd.dylib
refuse_library alfonso-desktop-pdf /opt/homebrew/opt/zstd/lib/libzstd.dylib
refuse_library alfonso-desktop-drag /opt/homebrew/opt/zstd/lib/libzstd.dylib
refuse_library AlfonsoDockTile /usr/local/lib/libzstd.dylib
refuse_library fixture.dylib /usr/lib/../../usr/local/lib/libzstd.dylib
refuse_library alfonso-desktop '@rpath/fixture.dylib' /usr/local/lib
refuse_library alfonso-desktop '@executable_path/../Frameworks/missing.dylib'
echo 'Passed: system and bundled libraries accepted, Homebrew and unresolved library dependencies refused'

if command -v pwsh >/dev/null; then
    python3 "$scripts/test-package-windows-archives.py"
else
    echo 'Skipped: Windows packaging tests require PowerShell'
fi

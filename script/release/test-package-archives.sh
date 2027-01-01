#!/usr/bin/env bash
set -euo pipefail

scripts=$(cd "$(dirname "$0")" && pwd)
# take-ck builds and runs a host tool, even for an Arm64 package. Git Bash
# supplies a different link.exe, and a cross compiler targets the wrong CPU.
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
verify, = [i for i, step in enumerate(steps) if 'python script/first-install/take-ck.py ' in step]
msvc, = [i for i, step in enumerate(steps) if step.startswith('uses: ilammy/msvc-dev-cmd@')]
if verify >= msvc or re.search(r'^\s*shell:', steps[verify], re.M):
    sys.exit('Build the Setup verifier in the native shell before choosing the Windows target')
# Windows process variables ignore case. In Bash the MSVC variable Platform
# can leave $PLATFORM empty, so pass the target name directly.
if 'take-ck.py ${{ inputs.platform }} ' not in steps[verify]:
    sys.exit('Pass the package platform directly to the Setup verifier')
# A rehearsal-only step would leave a release without a distinct Mac installer.
copy, = [step for step in steps if 'python script/release/mac-setup-program.py' in step]
if not re.search(r"^\s*if: runner.os == 'macOS' && steps.ck.outputs.setup_available == 'true'$", copy, re.M):
    sys.exit('Prepare the Mac installer for release builds as well as rehearsals')
directory = 'target/${{ inputs.target }}/release/'
args = copy.split('python script/release/mac-setup-program.py', 1)[1].split('\n', 1)[1]
args = [line.strip() for line in args.splitlines() if line.startswith('          ')]
if args != [directory + 'alfonso-desktop', directory + 'alfonso-setup']:
    sys.exit('Prepare the Mac installer from the release executable for the same target')
if '--setup-ck target/setup-ck/ck "$SOURCE/alfonso-setup"' not in workflow:
    sys.exit('Sign the Mac installer with its own executable')
upload, = [i for i, step in enumerate(steps) if 'id: upload-archives' in step]
for name in (
    'Keep the verified Intel Setup decision with the archives',
    'Check the license texts inside the finished archive',
    'Check the license texts inside the finished Alfonso Setup archive',
    'Verify the bootstrap program and its license texts inside Setup',
):
    position, = [i for i, step in enumerate(steps) if step.startswith('name: ' + name + '\n')]
    if (position < upload) != name.startswith('Keep'):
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
# In a GitHub job this variable would make the packing scripts take the run
# for a tag build.
unset GITHUB_EVENT_NAME
unset GITHUB_OUTPUT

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
ck_notices="ck-$notices"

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

# Alfonso Setup's `ck` is taken through script/first-install, which checks the
# release index's signature before it names an archive. Here the index, the
# archive and the check of the signature are stand-ins, so nothing goes out.
mkdir mock
# make_ck TEXT [FORM]: the archives hold the program alone, or in another FORM,
# its license texts or something that must be refused beside it.
make_ck() {
    python3 - "$1" "${2:-alone}" "${3:-}" <<'PY'
import hashlib
import json
import pathlib
import stat
import sys
import zipfile

texts = 'THIRD-PARTY-NOTICES.md'
link = zipfile.ZipInfo(texts)
link.create_system = 3
link.external_attr = (stat.S_IFLNK | 0o777) << 16
beside = {
    'alone': [],
    'with texts': [(texts, 'ck license texts: caf\u00e9\n'.encode())],
    'another file': [('README.md', b'read me')],
    'three files': [(texts, b'texts'), ('README.md', b'read me')],
    'empty texts': [(texts, b'')],
    'linked texts': [(link, b'/etc/passwd')],
    'large texts': [(texts, bytes(8 * 1024**2 + 1))],
}[sys.argv[2]]
manifest = {}
targets = ['darwin-arm64', 'linux-x64', 'linux-arm64', 'windows-x64', 'windows-arm64']
if sys.argv[3] == 'intel':
    targets.append('darwin-x64')
for target in targets:
    name = 'ck.exe' if target.startswith('windows-') else 'ck'
    binary = f'{sys.argv[1]} for {target}\n'.encode()
    path = pathlib.Path('mock', target + '.zip')
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as archive:
        archive.writestr(name, binary)
        for member, contents in beside:
            archive.writestr(member, contents)
    data = path.read_bytes()
    manifest[target] = {
        'url': f'https://example.invalid/{target}.zip', 'bytes': len(data), 'reports': '1.2.3',
        'sha256': hashlib.sha256(data).hexdigest(), 'executable_sha256': hashlib.sha256(binary).hexdigest(),
    }
pathlib.Path('mock', 'manifest.json').write_text(json.dumps(manifest))
PY
}
make_ck 'signed ck'
export MOCK="$fixture/mock"
cat > mock/curl <<'BASH'
#!/usr/bin/env bash
set -euo pipefail
out= headers= url=${!#}
while [[ $# -gt 1 ]]; do
    case "$1" in -o) out=$2; shift ;; -D) headers=$2; shift ;; esac
    shift
done
case "$url" in
    https://cortexkit.io/releases/v1/index.json) echo '{}' > "$out"; echo 'HTTP/2 200' > "$headers" ;;
    https://example.invalid/*) cp "$MOCK/${url##*/}" "$out" ;;
    *) echo "unexpected download: $url" >&2; exit 97 ;;
esac
BASH
cat > mock/cargo <<'BASH'
#!/usr/bin/env bash
set -euo pipefail
[[ "$1" == run && " $* " == *'/script/first-install/Cargo.toml '* && -s "${!#}/index.json" && -s "${!#}/index.headers" ]] || exit 97
if [[ -e "$MOCK/refused" ]]; then
    echo 'Error: "release index refused: SignatureInvalid"' >&2
    exit 1
fi
cat "$MOCK/manifest.json"
BASH
chmod +x mock/curl mock/cargo
take_ck() { PATH="$fixture/mock:$PATH" python3 "$scripts/../first-install/take-ck.py" "$@"; }

# Skip the Intel installer only when the verified list names no Intel ck.
intel_ck='setup ck/darwin-x64/ck'
intel_record="${intel_ck%/*}/setup-availability-darwin-x64.txt"
make_ck 'signed ck' 'with texts' intel
GITHUB_OUTPUT="$fixture/intel-output" take_ck darwin-x64 "$intel_ck"
grep -Fxq 'setup_available=true' intel-output
[[ $(<"$intel_record") == true && -x "$intel_ck" ]]
make_ck 'signed ck' 'with texts'
: > intel-output
GITHUB_OUTPUT="$fixture/intel-output" take_ck darwin-x64 "$intel_ck" > output
grep -Fxq 'setup_available=false' intel-output
[[ $(<"$intel_record") == false && ! -e "$intel_ck" && ! -e "${intel_ck%/*}/$ck_notices" ]]
[[ $(wc -l < output) -eq 1 ]]
touch mock/refused
: > intel-output
if GITHUB_OUTPUT="$fixture/intel-output" take_ck darwin-x64 "$intel_ck" 2> error; then
    echo 'Intel ck verification failure was treated as absence' >&2
    exit 1
fi
grep -Fq 'release index refused' error
[[ ! -e "$intel_record" && ! -s intel-output ]]
rm mock/refused
printf '{}\n' > mock/manifest.json
if take_ck darwin-x64 "$intel_ck" 2> error; then
    echo 'An incomplete verifier result was treated as absence' >&2
    exit 1
fi
grep -Fq 'incomplete verified ck manifest' error
[[ ! -e "$intel_record" ]]
echo 'Passed: verified Intel Setup decision, stale files removed, verifier failure is not absence'

refuse_ck() {
    local reason=$1
    if take_ck linux-x64 refused/ck 2> error; then
        echo "Took a ck although: $reason" >&2
        exit 1
    fi
    grep -Fq "$reason" error
    [[ ! -e refused/ck && ! -e "refused/$ck_notices" && ! -e refused/ck-version.txt ]]
}
# A ck taken before, and its license texts, must not stay behind when a later
# one is refused.
make_ck 'signed ck' 'with texts'
take_ck linux-x64 refused/ck
[[ -s "refused/$ck_notices" ]]
touch mock/refused
refuse_ck 'release index refused'
rm mock/refused
cp mock/linux-x64.zip aside.zip
printf 'x' >> mock/linux-x64.zip
refuse_ck 'linux-x64: archive mismatch'
mv aside.zip mock/linux-x64.zip
python3 -c 'import json; p = "mock/manifest.json"; m = json.load(open(p)); m["linux-x64"]["executable_sha256"] = "0" * 64; json.dump(m, open(p, "w"))'
refuse_ck 'linux-x64: executable mismatch'
for form in 'another file' 'three files'; do
    make_ck 'signed ck' "$form"
    refuse_ck 'linux-x64: unexpected entries'
done
for form in 'empty texts' 'large texts'; do
    make_ck 'signed ck' "$form"
    refuse_ck "linux-x64: unexpected size of $notices"
done
make_ck 'signed ck' 'linked texts'
refuse_ck "linux-x64: $notices is not a file"
echo 'Passed: ck taken only from the signed index and checked whole, alone or with its license texts'

sha256() { sha256sum "$1" | cut -d ' ' -f 1; }
make_ck 'signed ck' 'with texts'
for arch in x64 arm64; do
    archive="alfonso-setup-linux-$arch.zip"
    ck="setup ck/linux-$arch/ck"
    take_ck "linux-$arch" "$ck"
    verified=$(sha256 "$ck")
    # A tag build packs a ck whose license texts came with it.
    GITHUB_EVENT_NAME=push bash "$scripts/package-unix-archives.sh" linux "$arch" "$source" dist "$ck"
    check_archive "$archive" alfonso-setup alfonso-desktop-bus ck "$notices" "$ck_notices"
    python3 "$scripts/../first-install/check-setup.py" "linux-$arch" "${ck%/*}" dist
    [[ $(<"dist/setup-ck-linux-$arch.txt") == 1.2.3 ]]
    diff -u <(printf -- '%s\n' '-rwxr-xr-x alfonso-setup' '-rwxr-xr-x alfonso-desktop-bus' '-rwxr-xr-x ck' "-rw-r--r-- $notices" "-rw-r--r-- $ck_notices" | sort) \
        <(unzip -Z "dist/$archive" | awk '$1 ~ /^-/ { print $1, $NF }' | sort)
    unzip -oq "dist/$archive" -d linux-setup-check
    cmp linux-setup-check/alfonso-setup "$source/alfonso-desktop"
    cmp linux-setup-check/alfonso-desktop-bus "$source/alfonso-desktop-bus"
    [[ "$(sha256 linux-setup-check/ck)" == "$verified" ]]
    [[ "$(cat linux-setup-check/ck)" == "signed ck for linux-$arch" ]]
    cmp "linux-setup-check/$notices" "$source/$notices"
    printf 'ck license texts: caf\303\251\n' | cmp - "linux-setup-check/$ck_notices"
    # Packing Alfonso Setup leaves the regular archive beside it alone.
    diff -u <(printf '%s\n' "${linux_programs[@]}" "$notices" alfonso.png | sort) <(unzip -Z1 "dist/alfonso-desktop-linux-$arch.zip" | sort)
done
if python3 "$scripts/../first-install/check-setup.py" linux-arm64 'setup ck/linux-x64' dist 2> error; then
    echo 'Verified a bootstrap for the wrong processor' >&2
    exit 1
fi
grep -Fq 'ck differs from the verified download' error
for old in 0.25.53 0.25.63 0.25.64; do
    printf '%s\n' "$old" > 'setup ck/linux-x64/ck-version.txt'
    if python3 "$scripts/../first-install/check-setup.py" linux-x64 'setup ck/linux-x64' dist 2> error; then
        echo "Accepted ck $old for first installation" >&2
        exit 1
    fi
    grep -Fq 'requires ck 0.25.65' error
done
printf '0.25.65\n' > 'setup ck/linux-x64/ck-version.txt'
python3 "$scripts/../first-install/check-setup.py" linux-x64 'setup ck/linux-x64' dist
mv "$source/alfonso-desktop-bus" bus-aside
if bash "$scripts/package-unix-archives.sh" linux x64 "$source" incomplete 'setup ck/linux-x64/ck' 2> error; then
    echo 'Packaged Alfonso Setup without its desktop bus helper' >&2
    exit 1
fi
grep -Fq 'Missing release executable: build output/alfonso-desktop-bus' error
mv bus-aside "$source/alfonso-desktop-bus"
[[ ! -e incomplete ]]
if bash "$scripts/package-unix-archives.sh" linux x64 "$source" incomplete 'missing ck' 2> error; then
    echo 'Packaged Alfonso Setup without its ck' >&2
    exit 1
fi
grep -Fq 'Missing release executable: missing ck' error
[[ ! -e incomplete ]]

# A ck without license texts, taken where one with them was, leaves none behind.
# A tag build stops at it; any other build says so in one line and goes on.
make_ck 'signed ck'
ck='setup ck/linux-x64/ck'
[[ -s "setup ck/linux-x64/$ck_notices" ]]
take_ck linux-x64 "$ck"
[[ ! -e "setup ck/linux-x64/$ck_notices" ]]
if GITHUB_EVENT_NAME=push bash "$scripts/package-unix-archives.sh" linux x64 "$source" incomplete "$ck" 2> error; then
    echo 'A tag build packaged Alfonso Setup without the license texts of its ck' >&2
    exit 1
fi
grep -Fxq "A tag build of Alfonso Setup needs the license texts of its ck: setup ck/linux-x64/$ck_notices" error
[[ ! -e incomplete ]]
GITHUB_EVENT_NAME=workflow_dispatch bash "$scripts/package-unix-archives.sh" linux x64 "$source" dist "$ck" 2> error
diff -u <(echo "Alfonso Setup is packed without the license texts of its ck: setup ck/linux-x64/$ck_notices") error
check_archive alfonso-setup-linux-x64.zip alfonso-setup alfonso-desktop-bus ck "$notices"
echo 'Passed: both Alfonso Setup archives for Linux, ck unchanged, missing ck, ck with and without license texts'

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
    for ck in '' 'setup ck/linux-arm64/ck'; do
        if bash "$scripts/package-unix-archives.sh" linux arm64 "$source" incomplete ${ck:+"$ck"} 2> error; then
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
                               ('setup', 'Alfonso Setup', [program, 'Helpers/ck'])]:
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
intel_setup="$mac/x64/Alfonso Setup.app/Contents"
mkdir -p "${intel_ck%/*}"
cp "$intel_setup/Helpers/ck" "$intel_ck"
echo 'ck license text' > "$intel_setup/Resources/$ck_notices"
cp "$intel_setup/Resources/$ck_notices" "${intel_ck%/*}/$ck_notices"
printf '1.2.3\n' > "${intel_ck%/*}/ck-version.txt"
mac_package x64 "$mac/x64" dist "$intel_ck"
(cd dist && shasum -c alfonso-setup-darwin-x64.zip.sha256)
python3 "$scripts/../first-install/check-setup.py" darwin-x64 "${intel_ck%/*}" dist
[[ ! -e incomplete ]]
echo 'Passed: both Mac archive names and checksums, Intel Setup, incorrect version and mixed Mach-O architectures refused'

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

if ! command -v pwsh >/dev/null; then
    echo 'Skipped: Windows packaging tests require PowerShell'
    exit 0
fi
printf 'fake PE app\n' > "$source/alfonso-desktop.exe"
printf 'fake PE PDF reader\n' > "$source/alfonso-desktop-pdf.exe"
printf 'fake PE launcher\n' > "$source/alfonso-launcher.exe"
for arch in x64 arm64; do
    archive="alfonso-desktop-windows-$arch.zip"
    pwsh -NoProfile -File "$scripts/package-windows-archives.ps1" -SourceDirectory "$source" -DistDirectory dist -Arch "$arch"
    check_archive "$archive" Alfonso.exe alfonso-desktop-pdf.exe alfonso-launcher.exe "$notices" Alfonso.ico
    unzip -oq "dist/$archive" -d windows-check
    cmp windows-check/Alfonso.exe "$source/alfonso-desktop.exe"
    cmp windows-check/alfonso-desktop-pdf.exe "$source/alfonso-desktop-pdf.exe"
    cmp windows-check/alfonso-launcher.exe "$source/alfonso-launcher.exe"
    cmp "windows-check/$notices" "$source/$notices"
    cmp windows-check/Alfonso.ico "$scripts/../../assets/icon/Alfonso.ico"
done
make_ck 'signed ck' 'with texts'
for arch in x64 arm64; do
    archive="alfonso-setup-windows-$arch.zip"
    ck="setup ck/windows-$arch/ck.exe"
    take_ck "windows-$arch" "$ck"
    verified=$(sha256 "$ck")
    GITHUB_EVENT_NAME=push pwsh -NoProfile -File "$scripts/package-windows-archives.ps1" \
        -SourceDirectory "$source" -DistDirectory dist -Arch "$arch" -SetupCk "$ck"
    check_archive "$archive" 'Alfonso Setup.exe' ck.exe "$notices" "$ck_notices"
    python3 "$scripts/../first-install/check-setup.py" "windows-$arch" "${ck%/*}" dist
    unzip -oq "dist/$archive" -d windows-setup-check
    cmp 'windows-setup-check/Alfonso Setup.exe' "$source/alfonso-desktop.exe"
    [[ "$(sha256 windows-setup-check/ck.exe)" == "$verified" ]]
    cmp "windows-setup-check/$notices" "$source/$notices"
    printf 'ck license texts: caf\303\251\n' | cmp - "windows-setup-check/$ck_notices"
done
if pwsh -NoProfile -File "$scripts/package-windows-archives.ps1" -SourceDirectory "$source" \
    -DistDirectory incomplete-windows -Arch x64 -SetupCk missing-ck.exe > error 2>&1; then
    echo 'Packaged Alfonso Setup for Windows without its ck' >&2
    exit 1
fi
grep -Fq 'Missing release binary: missing-ck.exe' error
[[ ! -e incomplete-windows ]]
make_ck 'signed ck'
ck='setup ck/windows-x64/ck.exe'
take_ck windows-x64 "$ck"
if GITHUB_EVENT_NAME=push pwsh -NoProfile -File "$scripts/package-windows-archives.ps1" -SourceDirectory "$source" \
    -DistDirectory incomplete-windows -Arch x64 -SetupCk "$ck" > error 2>&1; then
    echo 'A tag build packaged Alfonso Setup for Windows without the license texts of its ck' >&2
    exit 1
fi
grep -Fq 'A tag build of Alfonso Setup needs the license texts of its ck' error
[[ ! -e incomplete-windows ]]
GITHUB_EVENT_NAME=workflow_dispatch pwsh -NoProfile -File "$scripts/package-windows-archives.ps1" \
    -SourceDirectory "$source" -DistDirectory dist -Arch x64 -SetupCk "$ck" > output
[[ "$(wc -l < output)" -eq 1 ]]
grep -Fq 'Alfonso Setup is packed without the license texts of its ck: ' output
check_archive alfonso-setup-windows-x64.zip 'Alfonso Setup.exe' ck.exe "$notices"
echo 'Passed: both Alfonso Setup archives for Windows, ck unchanged, missing ck, ck with and without license texts'
mv "$source/$notices" notices-aside
for ck in '' 'setup ck/windows-arm64/ck.exe'; do
    if pwsh -NoProfile -File "$scripts/package-windows-archives.ps1" -SourceDirectory "$source" \
        -DistDirectory incomplete-windows -Arch arm64 ${ck:+-SetupCk "$ck"} > error 2>&1; then
        echo 'Packaged a Windows archive without its license texts' >&2
        exit 1
    fi
    grep -Eq 'Missing license texts: build output[/\\]THIRD-PARTY-NOTICES\.md' error
    [[ ! -e incomplete-windows ]]
done
mv notices-aside "$source/$notices"
rm "$source/alfonso-desktop-pdf.exe"
if pwsh -NoProfile -File "$scripts/package-windows-archives.ps1" -SourceDirectory "$source" \
    -DistDirectory incomplete-windows -Arch arm64 > error 2>&1; then
    echo 'Packaged a Windows archive without its PDF reader' >&2
    exit 1
fi
grep -Eq 'Missing release binary: build output[/\\]alfonso-desktop-pdf\.exe' error
[[ ! -e incomplete-windows ]]
echo 'Passed: both Windows archive tuples, filenames, unchanged bytes, digests, missing PDF reader, missing license texts'

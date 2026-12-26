#!/usr/bin/env bash
# Build the Linux release on x86-64 without installing system packages.
set -euo pipefail
export LC_ALL=C

if [[ $# != 2 || ! -s "$1" ]]; then
    echo "Usage: $0 <THIRD-PARTY-NOTICES.md> <dist-dir>" >&2
    exit 2
fi
if [[ $(uname -s)/$(uname -m) != Linux/x86_64 ]]; then
    echo "The build needs an x86-64 Linux host." >&2
    exit 2
fi
notices=$(realpath "$1")
dist=$(realpath -m "$2")
cd -- "$(dirname -- "$0")/../.."

arm=aarch64-unknown-linux-gnu
x64=x86_64-unknown-linux-gnu
# Keep this version the one that the notices file passed in was made with.
rust_version=1.99.0
mkdir -p target
work=$(mktemp -d "$(realpath target)/cross-linux-arm64.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
sdk=$work/arm64
native=$work/amd64

download() {
    local url=$1 digest=$2 destination=$3
    curl --proto '=https' --tlsv1.2 --fail --silent --show-error --connect-timeout 20 --retry 3 \
        --location "$url" --output "$destination"
    printf '%s  %s\n' "$digest" "$destination" | sha256sum --strict --check
}

archive_fingerprint=F6ECB3762474EDA9D21B7022871920D1991BC93C
keyring=/usr/share/keyrings/ubuntu-archive-keyring.gpg
if [[ ! -r "$keyring" ]]; then
    # Debian does not ship the Ubuntu archive key. Bootstrap from the keyring
    # package digest published at packages.ubuntu.com/noble/ubuntu-keyring.
    download 'https://archive.ubuntu.com/ubuntu/pool/main/u/ubuntu-keyring/ubuntu-keyring_2023.11.28.1_all.deb' \
        36de43b15853ccae0028e9a767613770c704833f82586f28eb262f0311adb8a8 "$work/ubuntu-keyring.deb"
    dpkg-deb -x "$work/ubuntu-keyring.deb" "$work/keys"
    keyring=$work/keys$keyring
fi

init_apt() {
    local arch=$1 mirror=$2 apt_dir=$work/apt-$1 suite
    mkdir -p "$apt_dir"/{lists/partial,archives/partial,empty}
    touch "$apt_dir/status"
    for suite in noble noble-updates noble-security; do
        printf 'deb [arch=%s signed-by=%s,%s] %s %s main universe\n' \
            "$arch" "$keyring" "$archive_fingerprint" "$mirror" "$suite"
    done > "$apt_dir/sources.list"
    # Don't read the machine's package status, repository sources or apt hooks.
    # An empty status file makes apt fetch even dependencies already on the host.
    cat > "$apt_dir/apt.conf" <<EOF
Dir::Etc "$apt_dir";
Dir::Etc::parts "empty";
Dir::Etc::sourceparts "empty";
Dir::Etc::preferencesparts "empty";
Dir::Etc::sourcelist "$apt_dir/sources.list";
Dir::State::lists "$apt_dir/lists";
Dir::State::status "$apt_dir/status";
Dir::Cache::archives "$apt_dir/archives";
Dir::Cache::pkgcache "";
Dir::Cache::srcpkgcache "";
APT::Architecture "$arch";
APT::Architectures { "$arch"; };
APT::Update::Error-Mode "any";
Acquire::Languages "none";
Acquire::https::Timeout "30";
EOF
    APT_CONFIG=$apt_dir/apt.conf apt-get update
}

unpack_apt() {
    local arch=$1 root=$2 apt_dir=$work/apt-$1 deb
    shift 2
    mkdir -p "$root/.unpacked" || return
    APT_CONFIG=$apt_dir/apt.conf timeout "${apt_timeout:-30m}" \
        apt-get --yes --download-only --no-install-recommends install "$@" || return
    for deb in "$apt_dir"/archives/*.deb; do
        if [[ ! -e "$root/.unpacked/${deb##*/}" ]]; then
            dpkg-deb -x "$deb" "$root" || return
            touch "$root/.unpacked/${deb##*/}" || return
        fi
    done
}

prepare_sysroot() {
    # Unpacking packages does not create Ubuntu's top-level links into /usr.
    # Make absolute package symlinks relative so the host linker can't follow
    # them out of the sysroot.
    python3 - "$1" <<'PY'
import os
import sys
from pathlib import Path

root = Path(sys.argv[1])


def merge(source, destination):
    if not os.path.lexists(destination):
        source.rename(destination)
    elif all(path.is_dir() and not path.is_symlink() for path in (source, destination)):
        for entry in source.iterdir():
            merge(entry, destination / entry.name)
        source.rmdir()
    else:
        raise SystemExit(f"Conflicting package paths: {source} and {destination}")


for name in ("lib", "lib64", "bin", "sbin"):
    path = root / name
    usr_path = root / "usr" / name
    # A later package may replace a top-level alias with a real directory.
    if path.is_dir() and not path.is_symlink():
        merge(path, usr_path)
    if not os.path.lexists(path) and usr_path.is_dir():
        path.symlink_to(f"usr/{name}")
for directory, dirs, files in os.walk(root):
    for name in dirs + files:
        path = Path(directory) / name
        if path.is_symlink():
            target = os.readlink(path)
            if target.startswith("/"):
                path.unlink()
                path.symlink_to(os.path.relpath(root / target.lstrip("/"), path.parent))
PY
}

install_rust() {
    local digest=$3 package=$1-$rust_version-$2
    download "https://static.rust-lang.org/dist/$package.tar.xz" "$digest" "$work/$package.tar.xz"
    tar -xJf "$work/$package.tar.xz" -C "$work"
    bash "$work/$package/install.sh" --prefix="$work/rust" --disable-ldconfig
    rm -rf -- "${work:?}/$package" "$work/$package.tar.xz"
}

write_tool() {
    local wrapper=$1 host_libs=$2
    shift 2
    {
        printf '#!/usr/bin/env bash\n'
        if [[ -n "$host_libs" ]]; then
            printf 'export LD_LIBRARY_PATH=%q${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}\n' "$host_libs"
        fi
        printf 'exec'
        printf ' %q' "$@"
        printf ' "$@"\n'
    } > "$wrapper"
    chmod +x "$wrapper"
}

configure_target() {
    local target=$1 root=$2 multiarch=$3 cc=$4 cxx=$5 ar=$6 host_libs=${7:-}
    local env_target=${target//-/_} prefix=CARGO_TARGET_${target^^} libdir=$root/usr/lib/$multiarch
    prefix=${prefix//-/_}
    # The target-only settings leave proc macros and build scripts on the host.
    # In particular, pkg-config must not search the host's .pc files.
    unset PKG_CONFIG_PATH
    export "PKG_CONFIG_PATH_$env_target=" \
        "PKG_CONFIG_SYSROOT_DIR_$env_target=$root" \
        "PKG_CONFIG_LIBDIR_$env_target=$libdir/pkgconfig:$root/usr/share/pkgconfig" \
        "PKG_CONFIG_ALLOW_CROSS_$env_target=1" \
        "CC_$env_target=$work/$target-cc" "CXX_$env_target=$work/$target-cxx" \
        "AR_$env_target=$work/$target-ar" "${prefix}_LINKER=$work/$target-cc"
    # -B uses Ubuntu's target startup objects; rpath-link lets ld find
    # transitive dependencies in the sysroot without adding a runpath.
    local flags=("--sysroot=$root" "-B$libdir/" "-L$libdir" "-Wl,-rpath-link,$libdir")
    write_tool "$work/$target-cc" "$host_libs" "$cc" "${flags[@]}"
    write_tool "$work/$target-cxx" "$host_libs" "$cxx" "${flags[@]}"
    write_tool "$work/$target-ar" "$host_libs" "$ar"
}

probe_linker() {
    local probe=$work/probe env_target=${arm//-/_}
    mkdir -p "$probe/src"
    cat > "$probe/Cargo.toml" <<'EOF'
[package]
name = "alsa-xkbcommon-link-check"
version = "0.0.0"
edition = "2024"

[workspace]
EOF
    cat > "$probe/src/main.rs" <<'EOF'
use std::ffi::c_void;

#[link(name = "asound")]
unsafe extern "C" { fn snd_asoundlib_version() -> *const c_void; }
#[link(name = "xkbcommon")]
unsafe extern "C" { fn xkb_context_new(flags: u32) -> *mut c_void; }

fn main() {
    assert!(!unsafe { snd_asoundlib_version() }.is_null());
    assert!(!unsafe { xkb_context_new(0) }.is_null());
}
EOF
    local sysroot=PKG_CONFIG_SYSROOT_DIR_$env_target libdir=PKG_CONFIG_LIBDIR_$env_target
    PKG_CONFIG_PATH='' PKG_CONFIG_SYSROOT_DIR=${!sysroot} PKG_CONFIG_LIBDIR=${!libdir} \
        PKG_CONFIG_ALLOW_CROSS=1 pkg-config --cflags --libs alsa xkbcommon
    # Rust's link alone doesn't invoke the separate GNU assembler and archiver
    # that the C libraries built by Cargo will need.
    printf 'int probe(void) { return 0; }\n' | "$work/$arm-cc" -x c -c -o "$probe/probe.o" -
    "$work/$arm-ar" rcs "$probe/libprobe.a" "$probe/probe.o"
    cargo build --offline --manifest-path "$probe/Cargo.toml" --target "$arm"
    local binary=$CARGO_TARGET_DIR/$arm/debug/alsa-xkbcommon-link-check
    file "$binary"
    readelf -h "$binary"
    readelf -d "$binary"
}

export CARGO_TARGET_DIR=$work/cargo

echo 'Preparing Ubuntu 24.04 cross toolchain and a small Arm link test'
init_apt amd64 https://archive.ubuntu.com/ubuntu
init_apt arm64 https://ports.ubuntu.com/ubuntu-ports
unpack_apt amd64 "$native" gcc-13-aarch64-linux-gnu g++-13-aarch64-linux-gnu
unpack_apt arm64 "$sdk" libc6-dev libasound2-dev libxkbcommon-dev
prepare_sysroot "$sdk"

if command -v rustup >/dev/null && rustup run "$rust_version" rustc --version >/dev/null 2>&1; then
    export RUSTUP_TOOLCHAIN=$rust_version
fi
if [[ $(rustc --version) != "rustc $rust_version "* ]]; then
    install_rust rustc "$x64" 77171ba2a0345fdf2abc4fedda55d6de078dae7a68527c28be8c77dcc9604bd5
    install_rust cargo "$x64" d7674918d28093097614cd9728b6ca60db9ea3038f640f0bd1e9a4188c7568ce
    install_rust rust-std "$x64" 3e58dff2d0b72196b5ea4e90536e174d400de88564a52694686b81e091169933
    export PATH="$work/rust/bin:$PATH"
    install_rust rust-std "$arm" 1cf7e2ef58ed1cfa6f1adea18e155cbf254c1951f39e5f5e3376879f55fd64a4
elif [[ ! -d $(rustc --print sysroot)/lib/rustlib/$arm/lib ]]; then
    # The build image's rustup toolchain may be read-only. Point only the Arm
    # compilation at a writable Rust sysroot with the verified target stdlib.
    install_rust rust-std "$arm" 1cf7e2ef58ed1cfa6f1adea18e155cbf254c1951f39e5f5e3376879f55fd64a4
    export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS="--sysroot=$work/rust"
fi

# These are Ubuntu's host-side libraries for the Arm assembler and linker.
# Don't put the whole Ubuntu lib directory on the path: the host loader must
# keep using the host's glibc, and the target linker must only see Arm libs.
cross_host_libs=$work/cross-host-libs
mkdir -p "$cross_host_libs"
ln -s -- "$native/usr/lib/x86_64-linux-gnu/"lib*-arm64.so* "$cross_host_libs/"
configure_target "$arm" "$sdk" aarch64-linux-gnu \
    "$native/usr/bin/aarch64-linux-gnu-gcc-13" "$native/usr/bin/aarch64-linux-gnu-g++-13" \
    "$native/usr/bin/aarch64-linux-gnu-ar" "$cross_host_libs"
time probe_linker
if [[ ${CROSS_ARM64_PROBE_ONLY:-0} == 1 ]]; then exit; fi

# Keep both architectures on the same packages as the Ubuntu 24.04 release
# runners. Apt resolves all shared libraries that WebKitGTK brings with it.
release_deps=(libc6-dev libssl-dev libwebkit2gtk-4.1-dev libx11-dev libx11-xcb-dev
    libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libasound2-dev)
binaries=(alfonso-desktop alfonso-launcher alfonso-desktop-bus alfonso-desktop-pdf alfonso-desktop-page-view)

build_release() {
    local target=$1
    cargo build --locked --release --bin alfonso-desktop --target "$target"
    cargo build --locked --release -p alfonso-pdf-renderer --bin alfonso-desktop-pdf --target "$target"
    cargo build --locked --release -p alfonso-page-view --bin alfonso-desktop-page-view --target "$target"
    cargo build --locked --release -p alfonso-bus-helper --bin alfonso-desktop-bus --target "$target"
    cargo build --locked --release -p alfonso-launcher --bin alfonso-launcher --target "$target"
}

inspect_release() {
    local target=$1 machine=$2 name binary header dynamic
    for name in "${binaries[@]}"; do
        binary=$CARGO_TARGET_DIR/$target/release/$name
        file "$binary"
        header=$(readelf -h "$binary")
        printf '%s\n' "$header"
        if [[ $(awk -F ': *' '/^[[:space:]]*Machine:/ { print $2 }' <<< "$header") != "$machine" ]]; then
            echo "$binary: expected ELF machine $machine" >&2
            return 1
        fi
        dynamic=$(readelf -d "$binary")
        printf '%s\n' "$dynamic"
        if [[ $dynamic == *'(RPATH)'* || $dynamic == *'(RUNPATH)'* ]]; then
            echo "$binary: unexpected embedded library search path" >&2
            return 1
        fi
        awk '/\(NEEDED\)/ { gsub(/[\[\]]/, "", $NF); print $NF }' <<< "$dynamic" \
            | sort -u > "$work/$target-$name.needed"
    done
}

echo "Building Arm release (${SECONDS}s since start)"
unpack_apt arm64 "$sdk" "${release_deps[@]}"
prepare_sysroot "$sdk"
if [[ ! -r "$sdk/lib/aarch64-linux-gnu/libm.so.6" || ! -x "$sdk/lib/ld-linux-aarch64.so.1" ]]; then
    echo "Incomplete Arm sysroot: Ubuntu's libc linker paths must resolve under $sdk/lib." >&2
    exit 1
fi
time build_release "$arm"
inspect_release "$arm" AArch64
programs=$CARGO_TARGET_DIR/$arm/release
floor=$(bash script/release/check-glibc.sh "$programs")
echo "Arm release requires glibc $floor"
cp -- "$notices" "$programs/THIRD-PARTY-NOTICES.md"
bash script/release/package-unix-archives.sh linux arm64 "$programs" "$dist"

echo "Building x86-64 control (${SECONDS}s since start)"
unpack_apt amd64 "$native" "${release_deps[@]}"
prepare_sysroot "$native"
configure_target "$x64" "$native" x86_64-linux-gnu "$(command -v gcc)" "$(command -v g++)" "$(command -v ar)"
time build_release "$x64"
inspect_release "$x64" 'Advanced Micro Devices X86-64'
native_floor=$(bash script/release/check-glibc.sh "$CARGO_TARGET_DIR/$x64/release")
echo "GLIBC floor: arm64=$floor; x86-64 Ubuntu 24.04 control=$native_floor"
for name in "${binaries[@]}"; do
    echo "Comparing $name direct shared library dependencies (x64 -> arm64)"
    if diff -u --label x64 --label arm64 "$work/$x64-$name.needed" "$work/$arm-$name.needed"; then
        echo 'No differences.'
    else
        result=$?
        if (( result != 1 )); then exit "$result"; fi
    fi
done

pdf_smoke() {
    local qemu=$1
    # Generate a document and encode and decode its pipe messages with the
    # same test support and wire types used by the PDF renderer tests.
    rustc --edition 2024 --crate-name alfonso_pdf_wire --crate-type rlib \
        --cfg 'feature="test-support"' crates/pdf-wire/src/lib.rs -o "$work/libalfonso_pdf_wire.rlib" || return
    cat > "$work/pdf-smoke.rs" <<'EOF'
use alfonso_pdf_wire::{Measure, Request, synthetic};
use std::process::{Command, Stdio};

fn main() {
    let mut args = std::env::args_os().skip(1);
    let mut renderer = Command::new(args.next().unwrap())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let fixture = synthetic::text_page();
    Request::measure(fixture.bytes).unwrap().write_to(&mut renderer.stdin.take().unwrap()).unwrap();
    let output = renderer.wait_with_output().unwrap();
    assert!(output.status.success(), "renderer exited with {}", output.status);
    let measured = Measure::read_from(&mut output.stdout.as_slice()).unwrap();
    assert_eq!(measured.pages(), fixture.pages);
    println!("Arm PDF helper measured {} page(s) under QEMU", measured.count());
}
EOF
    rustc --edition 2024 --crate-name pdf_smoke "$work/pdf-smoke.rs" \
        --extern "alfonso_pdf_wire=$work/libalfonso_pdf_wire.rlib" -o "$work/pdf-smoke" || return
    timeout --kill-after=10s 5m "$work/pdf-smoke" "$qemu" -L "$sdk" "$programs/alfonso-desktop-pdf"
}

sample_smoke() {
    local qemu=$1 apt_timeout=5m icd
    unpack_apt arm64 "$sdk" libvulkan1 mesa-vulkan-drivers || return
    prepare_sysroot "$sdk" || return
    # Mesa 25 uses the unqualified manifest name; older Noble packages
    # include the architecture in the name.
    icd=$sdk/usr/share/vulkan/icd.d/lvp_icd.json
    if [[ ! -s "$icd" ]]; then
        icd=$sdk/usr/share/vulkan/icd.d/lvp_icd.aarch64.json
    fi
    if [[ ! -s "$icd" ]]; then
        echo 'No Arm64 Mesa Lavapipe ICD found.' >&2
        return 1
    fi
    mkdir -m 700 "$work/runtime" || return
    # Pin the Arm software driver; a host GPU driver cannot be loaded by QEMU.
    timeout --kill-after=10s 20m env -u DISPLAY -u WAYLAND_DISPLAY \
        XDG_RUNTIME_DIR="$work/runtime" VK_DRIVER_FILES="$icd" \
        "$qemu" -L "$sdk" "$programs/alfonso-desktop" --sample --size 1280x800 \
        --snap "$work/out.png" || return
    python3 - "$work/out.png" <<'PY' || return
import struct
import sys

with open(sys.argv[1], "rb") as image:
    header = image.read(24)
assert header[:8] == b"\x89PNG\r\n\x1a\n" and header[12:16] == b"IHDR"
assert struct.unpack(">II", header[16:24]) == (1280, 800)
PY
    cp -- "$work/out.png" "$dist/sample-arm64.png" || return
    echo 'Arm sample drew a 1280x800 PNG under QEMU.'
}

echo "Trying QEMU runtime checks (${SECONDS}s since start)"
if apt_timeout=5m unpack_apt amd64 "$native" qemu-user-static && [[ -x "$native/usr/bin/qemu-aarch64-static" ]]; then
    qemu=$native/usr/bin/qemu-aarch64-static
    time pdf_smoke "$qemu" || echo "Arm PDF smoke check failed (exit $?)." >&2
    time sample_smoke "$qemu" || echo "Arm Vulkan smoke check failed (exit $?)." >&2
else
    echo 'Static qemu-aarch64 could not be unpacked; skipping runtime checks.' >&2
fi
echo "Finished in ${SECONDS}s; archive and digest are in $dist"

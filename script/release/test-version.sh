#!/usr/bin/env bash
# Keep this test compatible with macOS's Bash 3.2.
set -euo pipefail

scripts=$(cd "$(dirname "$0")" && pwd)
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
cd "$fixture"
mkdir -p src dep/src
printf '%s\n' '[package]' 'name = "alfonso-desktop"' 'version = "0.1.0"' \
    'edition = "2024"' '[dependencies]' 'dep = { path = "dep", version = "0.1.0" }' > Cargo.toml
printf '%s\n' '[package]' 'name = "dep"' 'version = "0.1.0"' 'edition = "2024"' > dep/Cargo.toml
printf '%s\n' 'use dep as _;' 'fn main() { print!("{}", env!("CARGO_PKG_VERSION")); }' > src/main.rs
touch dep/src/lib.rs
cargo generate-lockfile --offline
cp Cargo.toml manifest.before
cp Cargo.lock lock.before

export GITHUB_OUTPUT="$fixture/output" GITHUB_STEP_SUMMARY="$fixture/summary"
GITHUB_EVENT_NAME=workflow_dispatch GITHUB_RUN_NUMBER=17 python3 "$scripts/version.py" .
printf 'version=0.1.0\nlabel=0.1.0-rehearsal.17\n' | diff -u - "$GITHUB_OUTPUT"
grep -Fq '0.1.0-rehearsal.17' "$GITHUB_STEP_SUMMARY"
cmp Cargo.toml manifest.before
cmp Cargo.lock lock.before

for branch in release/v1.2 release/v01.2.3 release/v1.2.3-rc.1 release/v1.2.3+build release/v1.2.3.4 v1.2.3; do
    if GITHUB_EVENT_NAME=push GITHUB_REF_NAME="$branch" python3 "$scripts/version.py" . 2> error; then
        echo "Accepted invalid release branch $branch" >&2
        exit 1
    fi
    grep -Fq 'expected release/vX.Y.Z' error
done
cmp Cargo.toml manifest.before
cmp Cargo.lock lock.before

lock_entry() {
    printf '\n[[package]]\nname = "alfonso-desktop"\nversion = "%s"\n' "$1"
}

refuse_lock() {
    local name=$1 reason=$2
    cp Cargo.lock refused.lock
    : > "$GITHUB_OUTPUT"
    if GITHUB_EVENT_NAME=push GITHUB_REF_NAME=release/v12.4.10 python3 "$scripts/version.py" . 2> error; then
        printf 'Accepted %s\n' "$name" >&2
        exit 1
    fi
    if ! grep -Fxq "$reason" error; then
        printf '%s: expected %s, got:\n' "$name" "$reason" >&2
        cat error >&2
        exit 1
    fi
    cmp Cargo.toml manifest.before
    cmp Cargo.lock refused.lock
    [[ ! -s "$GITHUB_OUTPUT" ]]
    printf 'Rejected: %s\n' "$name"
}

printf 'version = 4\n' > Cargo.lock
refuse_lock 'no alfonso-desktop lock entry' 'Cargo.lock does not contain a package named alfonso-desktop'
{ printf 'version = 4\n'; lock_entry 0.1.0; lock_entry 0.1.0; } > Cargo.lock
refuse_lock 'two local alfonso-desktop lock entries' 'Cargo.lock contains more than one local alfonso-desktop package'
{ printf 'version = 4\n'; lock_entry 0.1.0; printf 'source = "registry+https://github.com/rust-lang/crates.io-index"\n'; } > Cargo.lock
refuse_lock 'only a sourced alfonso-desktop lock entry' 'Cargo.lock lists alfonso-desktop only with a source; expected a local package'
{ printf 'version = 4\n'; lock_entry 0.2.0; } > Cargo.lock
refuse_lock 'one local alfonso-desktop lock entry at the wrong version' 'Cargo.lock must already contain the local alfonso-desktop package at 0.1.0'

cp lock.before Cargo.lock
: > "$GITHUB_OUTPUT"
GITHUB_EVENT_NAME=push GITHUB_REF_NAME=release/v12.4.10 python3 "$scripts/version.py" .
printf 'version=12.4.10\nlabel=12.4.10\n' | diff -u - "$GITHUB_OUTPUT"
cargo build --locked --offline --target-dir "$fixture/target"
[[ $(target/debug/alfonso-desktop) == 12.4.10 ]]
echo 'Passed: exactly one local alfonso-desktop lock entry at the manifest version'
echo 'Passed: rehearsal label without Cargo changes, six invalid branches, and the release version in a locked build'

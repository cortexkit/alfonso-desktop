#!/usr/bin/env bash
# The highest glibc version the Linux programs need, and a failure when that is
# newer than the oldest system the app is offered on: such a program ends at
# once there. crates/older-glibc keeps the programs to it.
# Inspect ELF version needs, not strings: embedded text is not a libc dependency.
set -euo pipefail
export LC_ALL=C

source=${1:?usage: $0 <binary-dir>}
# Red Hat 9's glibc. Ubuntu 22.04 has 2.35, Debian 12 has 2.36.
newest=2.34
requirements=()
for binary in alfonso-desktop alfonso-launcher alfonso-desktop-bus alfonso-desktop-page-view alfonso-desktop-pdf; do
    path="$source/$binary"
    if ! versions=$(readelf --version-info --wide "$path"); then
        echo "$binary: cannot read ELF version requirements: $path" >&2
        exit 1
    fi
    # Only version needs are imports; version definitions are exports.
    required=$(printf '%s\n' "$versions" | awk '
        /^Version needs section/ { needs = 1; next }
        /^Version .* section/ { needs = 0 }
        needs { for (i = 1; i < NF; i++) if ($i == "Name:" && $(i+1) ~ /^GLIBC_[0-9]+\.[0-9]+(\.[0-9]+)?$/) {
            version = $(i+1); sub(/^GLIBC_/, "", version); print version
        } }
    ' | sort -V | tail -n 1)
    if [[ -z "$required" ]]; then
        echo "$binary: no numeric GLIBC version requirements found in $path" >&2
        exit 1
    fi
    echo "$binary: highest required GLIBC_$required" >&2
    requirements+=("$required")
done
floor=$(printf '%s\n' "${requirements[@]}" | sort -V | tail -n 1)
if [[ $(printf '%s\n' "$floor" "$newest" | sort -V | tail -n 1) != "$newest" ]]; then
    echo "GLIBC_$floor is newer than GLIBC_$newest, the newest the programs may need" >&2
    exit 1
fi
echo "$floor"

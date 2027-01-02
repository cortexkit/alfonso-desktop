#!/usr/bin/env bash
# Check both products and print exactly the files that may be published.
# The records of Linux's minimum glibc version are not release downloads.
set -euo pipefail

cd "$1"
for platform in darwin-arm64 darwin-x64 linux-x64 linux-arm64 windows-x64 windows-arm64; do
    for product in alfonso-desktop alfonso-setup; do
        archive="$product-$platform.zip"
        test -s "$archive" || { echo "$archive is missing" >&2; exit 1; }
        shasum -a 256 "$archive" | cmp - "$archive.sha256" || {
            echo "$archive is not the file that its checksum names" >&2
            exit 1
        }
        printf '%s\n' "$archive" "$archive.sha256"
    done
done
for platform in linux-x64 linux-arm64; do
    grep -Eqx '[0-9]+\.[0-9]+(\.[0-9]+)?' "glibc-$platform.txt" || {
        echo "glibc-$platform.txt names no version" >&2
        exit 1
    }
done

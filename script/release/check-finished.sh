#!/usr/bin/env bash
# Checks that a folder holds the finished archives of all five systems, each as
# its checksum says, and the measured glibc of both Linux ones.
set -euo pipefail

cd "$1"
for platform in darwin-arm64 linux-x64 linux-arm64 windows-x64 windows-arm64; do
    # Alfonso Setup's archive must be whole too. It stays with the workflow run
    # and is not attached to the release, as setting CortexKit up from it is not
    # offered to people yet.
    for archive in "alfonso-desktop-$platform.zip" "alfonso-setup-$platform.zip"; do
        test -s "$archive" || { echo "$archive is missing" >&2; exit 1; }
        shasum -a 256 "$archive" | cmp - "$archive.sha256" || {
            echo "$archive is not the file that its checksum names" >&2
            exit 1
        }
    done
done
for platform in linux-x64 linux-arm64; do
    grep -Eqx '[0-9]+\.[0-9]+(\.[0-9]+)?' "glibc-$platform.txt" || {
        echo "glibc-$platform.txt names no version" >&2
        exit 1
    }
done

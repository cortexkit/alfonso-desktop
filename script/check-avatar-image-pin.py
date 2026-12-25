#!/usr/bin/env python3
"""Check every copied avatar image vector against its pinned SHA-256 digest."""

import hashlib
from pathlib import Path


def main():
    root = Path(__file__).resolve().parents[1] / "fixtures" / "avatar-image-v1"
    entries = (root / "SHA256SUMS").read_text(encoding="ascii").splitlines()
    verified = set()
    for line in entries:
        expected, name = line.split("  ", 1)
        if name in verified:
            raise SystemExit(f"duplicate checksum for {name}")
        actual = hashlib.sha256((root / name).read_bytes()).hexdigest()
        if actual != expected:
            raise SystemExit(f"{name}: expected {expected}, got {actual}")
        verified.add(name)
    copied = {path.name for path in root.iterdir()} - {"PROVENANCE.md", "SHA256SUMS"}
    if verified != copied or len(verified) != 10:
        raise SystemExit("expected checksums for seven images, two genomes and one manifest")
    print(f"avatar-image-v1: verified {len(verified)} pinned files")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Archive Cargo's compiled dependencies, not the workspace or Cargo home."""

import argparse
import json
from pathlib import Path
import subprocess
import tarfile
import tempfile


def dependency_paths(build_dir, profiles, packages):
    # Cargo 1.100 puts each dependency's artifacts, fingerprints and build
    # script output in its package directory, separate from final executables.
    external = {p["name"] for p in packages if p["source"] is not None}
    local = {p["name"] for p in packages if p["source"] is None}
    for profile in profiles:
        for name in sorted(external - local):
            path = build_dir / profile / "build" / name
            if path.is_dir() and not path.is_symlink():
                yield path


def cargo_metadata(*args):
    return json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version", "1", *args]))


def pack(archive, kind, target, limit, compare=None):
    metadata = cargo_metadata(*(["--filter-platform", target] if target else []))
    build_dir = Path(metadata["build_directory"])
    profiles = [Path("debug" if kind == "window" else "release")]
    if target:
        # Cargo builds proc macros and build scripts for the host, even for an
        # explicit native target. Keep both halves of that build.
        profiles.append(Path(target) / "release")
    paths = list(dependency_paths(build_dir, profiles, metadata["packages"]))
    if not paths:
        raise SystemExit("No compiled dependencies to cache")

    try:
        with archive.open("wb") as output:
            # A crate's .rmeta file is also inside its .rlib. The long window
            # finds such copies, which nearly halves the archive. 27 is the
            # largest one that zstd unpacks without being told.
            zstd = ["zstd", "-q", "-6", "--long=27", "-T0"]
            with subprocess.Popen(zstd, stdin=subprocess.PIPE, stdout=output) as zstd:
                assert zstd.stdin is not None
                with tarfile.open(fileobj=zstd.stdin, mode="w|") as tar:
                    for entry in paths:
                        tar.add(entry, arcname=entry.relative_to(build_dir).as_posix())
                zstd.stdin.close()
                if zstd.wait():
                    raise SystemExit("Could not compress compiled dependencies")
        size = archive.stat().st_size
        print(f"{kind} {target or 'native'}: {size:,} bytes (budget {limit:,})")
        if compare is not None and compare.is_file():
            previous_size = compare.stat().st_size
            print(f"Intel cache: {previous_size:,} bytes for windows alone; {size:,} combined; increase {size - previous_size:,} bytes")
        if size > limit:
            raise SystemExit("Compiled dependencies exceed their cache budget")
    except BaseException:
        archive.unlink(missing_ok=True)
        raise


def restore(archive, build_dir=None):
    if build_dir is None:
        build_dir = Path(cargo_metadata("--no-deps")["build_directory"])
    build_dir.parent.mkdir(parents=True, exist_ok=True)
    # Unpack separately so Cargo cannot see files from an incomplete archive.
    with tempfile.TemporaryDirectory(dir=build_dir.parent) as stage:
        with subprocess.Popen(["zstd", "-q", "-d", "-c", "--", str(archive)], stdout=subprocess.PIPE) as zstd:
            assert zstd.stdout is not None
            with tarfile.open(fileobj=zstd.stdout, mode="r|") as tar:
                tar.extractall(stage, filter="data")
            # Tar can stop at its end marker before zstd has read its checksum.
            while zstd.stdout.read(64 * 1024):
                pass
            if zstd.wait():
                raise SystemExit("Could not decompress compiled dependencies")
        root = Path(stage)
        for pattern in ("*/build/*", "*/*/build/*"):
            for package in root.glob(pattern):
                destination = build_dir / package.relative_to(root)
                destination.parent.mkdir(parents=True, exist_ok=True)
                package.rename(destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    subcommands = parser.add_subparsers(dest="command", required=True)
    reader = subcommands.add_parser("restore")
    reader.add_argument("archive", type=Path)
    writer = subcommands.add_parser("pack")
    writer.add_argument("archive", type=Path)
    writer.add_argument("kind", choices=("window", "mac-release-check", "package"))
    writer.add_argument("target")
    writer.add_argument("limit", type=int)
    writer.add_argument("--compare", type=Path)
    args = parser.parse_args()
    if args.command == "restore":
        restore(args.archive)
    else:
        pack(args.archive, args.kind, args.target, args.limit, args.compare)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Set the app version for a release build, or label a rehearsal without editing it."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
from typing import NoReturn


APP = "alfonso-desktop"
NUMBER = r"(?:0|[1-9][0-9]*)"
VERSION = rf"{NUMBER}\.{NUMBER}\.{NUMBER}"
# Cargo writes one package per block; a source in the next block is unrelated.
LOCK_PACKAGE = re.compile(r"(?ms)^\[\[package\]\][ \t]*\n(.*?)(?=^\[|\Z)")


def fail(message: str) -> NoReturn:
    raise SystemExit(message)


def manifest_version(root):
    metadata = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--locked", "--format-version", "1"],
        cwd=root, stdout=subprocess.PIPE, encoding="utf-8",
    )
    if metadata.returncode:
        fail("Could not read the app version with cargo metadata")
    manifest_path = (root / "Cargo.toml").resolve()
    for package in json.loads(metadata.stdout)["packages"]:
        if Path(package["manifest_path"]).resolve() == manifest_path:
            if package["name"] == APP and re.fullmatch(VERSION, package["version"]):
                return package["version"]
            break
    fail(f"Cargo.toml must contain the {APP} package with a stable X.Y.Z version")


def write_version(root, manifest, current, version):
    lock_path = root / "Cargo.lock"
    lock = lock_path.read_text(encoding="utf-8")
    named = [entry for entry in LOCK_PACKAGE.finditer(lock)
             if re.search(rf'(?m)^name[ \t]*=[ \t]*"{APP}"[ \t]*$', entry[1])]
    local = [entry for entry in named if not re.search(r"(?m)^source[ \t]*=", entry[1])]
    if not named:
        fail(f"Cargo.lock does not contain a package named {APP}")
    if not local:
        fail(f"Cargo.lock lists {APP} only with a source; expected a local package")
    if len(local) != 1:
        fail(f"Cargo.lock contains more than one local {APP} package")
    entry = local[0]
    updated_entry, changed_lock = re.subn(
        rf'(?m)^(version[ \t]*=[ \t]*"){re.escape(current)}("[ \t]*)$',
        rf"\g<1>{version}\2", entry[1],
    )
    if changed_lock != 1:
        fail(f"Cargo.lock must already contain the local {APP} package at {current}")

    # Keep every other locked version and checksum; Cargo will check the result
    # again with --locked when it resolves the build.
    manifest, changed_manifest = re.subn(
        rf'(?m)(^\[package\]\n(?:^(?!\s*\[)[^\n]*\n)*?^version\s*=\s*"){re.escape(current)}(")',
        rf"\g<1>{version}\2", manifest,
    )
    lock = lock[:entry.start(1)] + updated_entry + lock[entry.end(1):]
    if changed_manifest != 1:
        fail(f"Could not update exactly one {APP} version in Cargo.toml and Cargo.lock")
    for path, contents in ((root / "Cargo.toml", manifest), (lock_path, lock)):
        with path.open("w", encoding="utf-8", newline="\n") as stream:
            stream.write(contents)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="checkout containing Cargo.toml and Cargo.lock")
    args = parser.parse_args()
    event = os.environ.get("GITHUB_EVENT_NAME")
    manifest = (args.root / "Cargo.toml").read_text(encoding="utf-8")
    current = manifest_version(args.root)

    if event == "push":
        branch = os.environ.get("GITHUB_REF_NAME", "")
        if not re.fullmatch(rf"release/v{VERSION}", branch):
            fail(f"Invalid release branch {branch!r}: expected release/vX.Y.Z (no prerelease or build metadata)")
        version = label = branch.removeprefix("release/v")
        if current != version:
            write_version(args.root, manifest, current, version)
    elif event == "workflow_dispatch":
        run = os.environ.get("GITHUB_RUN_NUMBER", "")
        if not re.fullmatch(r"[1-9][0-9]*", run):
            fail("A rehearsal requires a positive GITHUB_RUN_NUMBER")
        version = current
        label = f"{version}-rehearsal.{run}"
    else:
        fail("Expected a push to a release branch or a manual release rehearsal")

    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8", newline="\n") as stream:
            stream.write(f"version={version}\nlabel={label}\n")
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8", newline="\n") as stream:
            stream.write(f"Build label: `{label}` (app version `{version}`).\n\n")
    print(f"Building {label} (app version {version})")


if __name__ == "__main__":
    main()

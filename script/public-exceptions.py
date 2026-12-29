#!/usr/bin/env python3
"""Keep the lists of samples and license texts that script/check-public-tree.py lets pass.

A sample recorded by another CortexKit product is never edited here. When one that already stands in a
public repository holds something the check reports, an exception lets exactly those bytes pass: it names
the file, the kind of finding, the file's digest and why the value is no private one. The same goes for the
license texts in licenses/, which must keep their authors' names and addresses, and for the app's compiled
icons in assets/icon/, whose bytes can happen to look like a site's name, and for the samples of the shared crate
that makes the pages of calls, which stands here as a copy.

    script/public-exceptions.py --reason "Ids made by the test program that recorded the sample" --category execution-id fixtures/NAME
    script/public-exceptions.py --prune

The first writes an exception for every sample under the paths that has a finding of that kind (of any
kind without --category), as the files stand in this checkout. The second removes the exceptions whose
sample is gone, has changed, or has no such finding any more. It leaves alone the few exceptions for names on
the private list, which it can't see.
"""

import argparse
from hashlib import sha256
from importlib import util
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
OTHERS = re.compile(
    r"(?:fixtures/([^/]+)/.+|(licenses)/.+|assets/(icon)/(?:macos/.+\.car|windows/.+\.ico))"
)
# These name what nobody may publish, so no sample may keep them.
NEVER = {"deny-list", "pem-key"}


def load_check():
    spec = util.spec_from_file_location("check_public_tree", ROOT / "script/check-public-tree.py")
    module = util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def list_of(path):
    """One list for each folder of samples, so that a folder taken out takes its list with it."""
    folder = OTHERS.fullmatch(path)
    return ROOT / "script/check-public-tree.exceptions" / f"{next(filter(None, folder.groups()))}.json"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("paths", nargs="*", help="samples under fixtures/ or texts under licenses/, or folders of them")
    parser.add_argument("--reason", help="why the values are no private ones, for a reader who doesn't know the sample")
    parser.add_argument("--category", action="append", help="only findings of this kind, as the check names it")
    parser.add_argument("--not-public", type=Path, help="a list of samples in no public repository; none of them passes")
    parser.add_argument("--prune", action="store_true", help="remove exceptions that no sample needs any more")
    args = parser.parse_args()
    os.chdir(ROOT)
    if args.prune == bool(args.paths) or bool(args.paths) != bool(args.reason and args.reason.strip()):
        parser.error("give paths with a --reason, or --prune alone")
    check = load_check()
    policy = lambda name: json.loads(Path(f"{check.POLICY}.{name}.json").read_text(encoding="utf-8"))
    rules = check.Rules(
        policy("hosts"), policy("synthetic"),
        {line.lower() for line in Path(f"{check.POLICY}.iana-tlds.txt").read_text().splitlines() if line[:1] != "#"},
        [],
    )

    def kinds(path):
        """The kinds of finding in the sample at `path`, and its digest."""
        data = Path(path).read_bytes()
        found, _, _ = check.scan_file(path, check.Entry(b"100644", b""), lambda _: data, rules, {}, {})
        return {category for category, _, _ in found}, sha256(data).hexdigest()

    if args.prune:
        for file in sorted((ROOT / "script/check-public-tree.exceptions").glob("*.json")):
            records = json.loads(file.read_text(encoding="utf-8"))
            kept = []
            for record in records:
                if record["category"] in NEVER:
                    kept.append(record)
                    continue
                found, digest = kinds(record["path"]) if Path(record["path"]).is_file() else (set(), "")
                if record["category"] in found and record["sha256"] == digest:
                    kept.append(record)
                else:
                    print(f"removed {record['category']} {record['path']}")
            write(file, kept)
        return 0

    tracked = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", *args.paths],
        check=True, stdout=subprocess.PIPE,
    ).stdout.decode().split("\0")[:-1]
    refused = set(args.not_public.read_text(encoding="utf-8").split()) if args.not_public else set()
    failed = 0
    for path in sorted(tracked):
        if not OTHERS.fullmatch(path):
            parser.error(f"{path} is no recorded sample or license text: change its value instead")
        found, digest = kinds(path)
        if args.category:
            found &= set(args.category)
        if not found:
            continue
        if path in refused or found & NEVER:
            print(f"no exception for {path}: it stands in no public repository, or holds a secret", file=sys.stderr)
            failed = 1
            continue
        file = list_of(path)
        records = json.loads(file.read_text(encoding="utf-8")) if file.exists() else []
        records = [record for record in records if record["path"] != path or record["category"] not in found]
        records.extend(
            {"path": path, "category": category, "sha256": digest, "reason": args.reason.strip()} for category in found
        )
        write(file, records)
        print(f"{path}: {', '.join(sorted(found))}")
    return failed


def write(file, records):
    if not records:
        file.unlink(missing_ok=True)
        return
    file.parent.mkdir(exist_ok=True)
    records.sort(key=lambda record: (record["path"], record["category"]))
    file.write_text(json.dumps(records, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


if __name__ == "__main__":
    raise SystemExit(main())

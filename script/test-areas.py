#!/usr/bin/env python3
"""Says which window tests no part of script/window-tests would run.

A part runs the tests whose names have one of its words and that no earlier
part runs, and an area's tests exist only in the parts built with that area. So
a module that stands under one part's word but belongs to another part's area
never runs. `script/window-tests --check` finds the same from the built tests,
at the very end of CI; this reads only the source.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def parts():
    script = (ROOT / "script/window-tests").read_text()
    groups = dict(re.findall(r"^(screens|others)='([^']*)'$", script, re.M))
    lines = re.search(r"^parts=\(\n(.*?)^\)$", script, re.M | re.S)[1].splitlines()
    found = []
    for line in lines:
        areas, words, *_ = line.strip().strip("\"'").split("|")
        if areas:
            found.append((set(groups[areas.lstrip("$")].split()), words.split()))
    return found


def body(text, start):
    depth = 1
    for at in range(start, len(text)):
        depth += {"{": 1, "}": -1}.get(text[at], 0)
        if depth == 0:
            return text[start:at]
    sys.exit("a tests_in! without its end")


def named(path):
    """The area's tests in `path`, as (area, the start of their names)."""
    module = path.relative_to(ROOT / "src").with_suffix("").parts
    if module[-1] in ("mod", "lib"):
        module = module[:-1]
    text = path.read_text()
    for use in re.finditer(r"\btests_in!\s*\{\s*(\w+):", text):
        inside = body(text, use.end())
        modules = re.findall(r"^\s*(?:pub(?:\([^)]*\))? )?mod (\w+)", inside, re.M)
        tests = re.findall(r"#\[test\]\s+(?:#\[[^\n]*\]\s+)*fn (\w+)", inside)
        for name in modules + tests:
            yield use[1], "::".join((*module, name, ""))


def lost(parts, tests):
    for area, name in tests:
        chosen = next((areas for areas, words in parts if any(word in name for word in words)), parts[-1][0])
        if area not in chosen:
            yield f"{name} is built with the area {area}, which its part in script/window-tests doesn't have"


def main():
    table = parts()
    # A rule that finds nothing in a case made for it would prove nothing.
    if len(list(lost(table, [("analytics", "screen_tests::x::"), ("screens", "screen_tests::x::")]))) != 1:
        sys.exit("script/test-areas.py doesn't understand the parts any more")
    tests = [test for path in sorted((ROOT / "src").rglob("*.rs")) for test in named(path)]
    faults = sorted(set(lost(table, tests)))
    print("\n".join(faults), file=sys.stderr)
    if faults or len(tests) < 100:
        sys.exit(1)


main()

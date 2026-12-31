#!/usr/bin/env python3
"""Finds a straight apostrophe in the sentences that Alfonso says itself.

    script/apostrophes.py [--write]

A person reads "isn’t", never "isn't". The check reads every string literal of
the Rust sources and refuses one with a word's straight apostrophe in it;
`--write` puts the curly one there. It leaves alone what nobody reads in the
window, and what is written by somebody else: comments, tests, logs, panics,
byte and raw strings, and words that the code looks for in another program's
text.
"""

import pathlib
import re
import subprocess
import sys

# In a word ("isn't", "Fonso's"), after a plural's s ("Fonsos' chats"), or
# first where a name is put before it ("'s copy").
WORD = re.compile(
    r"(?<=[A-Za-z0-9)}\]])'(?=(?:s|t|re|ve|ll|d|m)\b(?!'))|(?<=[a-z]s)'(?= [a-z])|\A'(?=s )"
)
# Calls whose text goes to a log or ends the program.
QUIET = re.compile(
    r"^(?:log_line|eprintln|println|eprint|print|panic|unreachable|todo|unimplemented|compile_error"
    r"|trace|debug|info|warn|error)!$"
    r"|^(?:expect|expect_err)$"
)
# Calls that look for the text instead of showing it.
SOUGHT = re.compile(
    r"^(?:contains|starts_with|ends_with|strip_prefix|strip_suffix|find|rfind|split|split_once"
    r"|rsplit_once|trim_start_matches|trim_end_matches|trim_matches|matches|replace|eq"
    r"|eq_ignore_ascii_case)$"
)
COMMENT_LINES = re.compile(r"^\s*//.*$", re.M)
# Words of another program: one that the app compares with, letter by letter,
# and one that a sample shows as Agent Coordination says it.
SERVED = {
    "crates/wire/src/wire/consent.rs": {"Review the vault's requested access."},
    "src/panes/permissions/scenes.rs": {"the rules can't be read"},
    "src/panes/settings/scenes/approval.rs": {
        "CortexKit can't ask whether it's you yet. Set it up with `ck setup \\\n     operator-prompt`. It needs your administrator password once."
    },
    "crates/core/src/panes/persona_template/vocabulary.rs": {
        "The choices the person made for this persona's options.",
        "Values only worker templates get: the task's demand, its contract and its lane.",
        "Supervisor's name",
    },
    "crates/wire/src/wire/callosum_recordings.rs": {
        "This computer couldn't ask whether it's you. Nothing was sent."
    },
    "src/source/approval_key/card_demand/integration/recovery_transfer.rs": {
        "Removing {taker} doesn't take the key back"
    },
    "crates/core/src/panes/ask_dialog/approval/recovery_transfer.rs": {
        "Removing {receiver} doesn't take the key back"
    },
    "crates/wire/src/wire/consent/folder_choice/sample.rs": {"Don't allow"},
    "crates/wire/src/wire/quick_sessions/described.rs": {
        "That folder doesn't exist on this computer. Choose another one, then start the session again.",
        "That's the whole disk or your whole home folder. Choose a folder inside it, then start the session again.",
        "That folder didn't answer. If your computer asks whether CortexKit may open it, allow it, then start the session again.",
    },
    "src/dialog/call/scenes/aft.rs": {
        "A completion reminder will be delivered automatically; don't poll."
    },
    "crates/wire/src/wire/consent/sandbox_escape.rs": {"Don't run"},
    "src/start_scenes.rs": {
        "Couldn't start its chat: the start folder no longer exists. "
        "Retire this Fonso and hire it again."
    },
}
RAW = re.compile(r'b?r(#*)"')
CHAR = re.compile(r"'(\\(?:u\{[0-9a-fA-F_]+\}|x..|.)|[^\\'])'")
CALLED = re.compile(r"([A-Za-z_][A-Za-z0-9_]*!?)\s*$")


def literals(source):
    """Each plain string literal's inside, as (start, end, calls): the calls
    around it, innermost last, each a name and which argument this is."""
    at, calls = 0, []
    while at < len(source):
        char = source[at]
        if source.startswith("//", at):
            end = source.find("\n", at)
            at = len(source) if end < 0 else end
        elif source.startswith("/*", at):
            depth, at = 1, at + 2
            while at < len(source) and depth:
                step = source[at : at + 2]
                depth += {"/*": 1, "*/": -1}.get(step, 0)
                at += 2 if step in ("/*", "*/") else 1
        elif (
            char in "rb"
            and not (at and (source[at - 1].isalnum() or source[at - 1] == "_"))
            and (raw := RAW.match(source, at))
        ):
            close = '"' + raw.group(1)
            at = source.find(close, raw.end()) + len(close)
        elif char == '"':
            end = at + 1
            while source[end] != '"':
                end += 2 if source[end] == "\\" else 1
            if not (at and source[at - 1] == "b"):
                yield at + 1, end, calls
            at = end + 1
        elif char == "'":
            one = CHAR.match(source, at)
            at = one.end() if one else at + 1
        else:
            if char in "([{":
                name = CALLED.search(source, max(0, at - 60), at) if char != "{" else None
                calls.append([name.group(1) if name else "", 0])
            elif char in ")]}" and calls:
                calls.pop()
            elif char == "," and calls:
                calls[-1][1] += 1
            at += 1


def unseen(source, start, end, calls):
    """Whether nobody reads this literal in the window."""
    for name, argument in calls:
        # An assertion says its message only where it fails.
        message = {"assert!": 1, "assert_eq!": 2, "assert_ne!": 2}
        if QUIET.match(name) or argument >= message.get(name.removeprefix("debug_"), sys.maxsize):
            return True
    before = source[max(0, start - 40) : start - 1].rstrip()
    after = source[end + 1 : end + 20].lstrip()
    return bool(
        (calls and SOUGHT.match(calls[-1][0]))
        or before.endswith(("==", "!="))
        or after.startswith(("=>", '| "', "=="))
    )


def main():
    root = pathlib.Path(__file__).resolve().parent.parent
    write = sys.argv[1:] == ["--write"]
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--", "src/*.rs", "crates/*.rs"],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    found = 0
    for name in filter(None, listed.split("\0")):
        path = root / name
        tested = "test" in name or "/examples/" in name or "/core/src/below/" in name
        if tested or not path.exists():
            continue
        source = path.read_text()
        # Most files have it only in their comments, and are read no further.
        if not WORD.search(COMMENT_LINES.sub("", source)):
            continue
        # A module of tests that stands in the file itself, not one named there.
        inside = re.search(r"#\[cfg\(test\)\]\nmod \w+ \{", source)
        tests = inside.start() if inside else -1
        pieces, last = [], 0
        for start, end, calls in literals(source):
            text = source[start:end]
            if 0 <= tests < start or not WORD.search(text) or unseen(source, start, end, calls):
                continue
            if text in SERVED.get(name, ()):
                continue
            found += 1
            if write:
                pieces += [source[last:start], WORD.sub("’", text)]
                last = end
            else:
                line = source.count("\n", 0, start) + 1
                print(f"{name}:{line}: a sentence has a straight apostrophe: {text!r}", file=sys.stderr)
        if pieces:
            path.write_text("".join(pieces) + source[last:])
    if found and not write:
        print("script/apostrophes.py --write puts the curly one there.", file=sys.stderr)
        return 1
    return 0


sys.exit(main())

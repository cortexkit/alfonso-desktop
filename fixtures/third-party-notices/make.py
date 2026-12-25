"""Writes sample.md with the shared notices action's own code and made-up projects.

    python3 fixtures/third-party-notices/make.py path/to/third-party-notices

The argument is the action's folder at the commit the README names. Only what
the action would read from Cargo and from the toolchain is made up here; every
line of the file is written by the action itself. Needs Python 3.11 or newer.
"""

import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, sys.argv[1])

import notices  # noqa: E402
from common import Component  # noqa: E402

# The program's own license comes first, and may look like a section of the file.
OWN = "MIT License\n\nCopyright (c) 2026 Example Authors\n\n## Rust libraries\n\n- [not-a-project](https://example.org) 1.0.0\n"
ALPHA = "MIT License\n\nCopyright (c) 2020 Alpha Authors\n"
SHARED = "MIT License\n\nThe text two projects share.\n"
# Everything that has a meaning in the file itself, inside one text.
TRICKY = (
    "# Licence of tricky\n"
    "\n"
    "## Rust standard library (Rust 9.9.9)\n"
    "\n"
    '<a id="license-text-1"></a>\n'
    "\n"
    "```\n"
    "a block in the text\n"
    "```\n"
    "\n"
    "- [not-a-project](https://example.org) 1.0.0\n"
    "\n"
    "[License text](#license-text-1)\n"
    "````\n"
    "\n"
    "## Other components\n"
    "\n"
    "None."  # The text has no line break at its end.
)
WINDOWS = "Written on Windows.\r\n\r\nWith a second line.\r\n"

PACKAGES = {
    # name, version: licence field, repository, what the action picks for it
    ("alpha", "1.0.0"): ("MIT", {"texts": {"MIT": {ALPHA}}}),
    ("alpha", "2.0.0"): ("MIT", {"texts": {"MIT": {ALPHA}}}),
    ("AppKit_like", "0.1.0"): ("MIT", {"texts": {"MIT": {SHARED}}}),
    ("borrowed", "0.3.0"): ("MIT", {
        "texts": {"MIT": {SHARED}},
        "origins": {SHARED: "[repository](https://github.com/example/borrowed), commit "
                            + "0123456789abcdef0123456789abcdef01234567, crates/borrowed\\_core/LICENSE"},
    }),
    ("both", "1.2.3"): ("MIT AND Unicode-3.0", {"texts": {"MIT": {SHARED}, "Unicode-3.0": {"Unicode terms.\n"}}}),
    ("fallback", "0.1.0"): ("0BSD", {
        "texts": {"0BSD": {"The 0BSD terms.\n"}},
        "standard": {"0BSD": ("Ann Example <ann@example.org>", "Bo [Builder]")},
    }),
    ("fallback-nameless", "0.2.0"): ("0BSD", {
        "texts": {"0BSD": {"The 0BSD terms.\n"}}, "standard": {"0BSD": ()},
    }),
    ("firefoxish", "0.5.0"): ("MPL-2.0", {"texts": {"MPL-2.0": {"The Mozilla terms.\n"}}}),
    ("further", "3.0.0"): ("Apache-2.0", {
        "texts": {"Apache-2.0": {"The Apache terms.\n"}},
        "extra": {"vendor/zlib/LICENSE": "The zlib terms.\n", "vendor/shared/LICENSE": SHARED},
    }),
    ("tricky", "1.0.0-rc.1+build.5"): ("MIT", {"texts": {"MIT": {TRICKY}}}),
    ("unmatched", "0.9.0"): ("MIT OR Apache-2.0", {
        "texts": {"MIT": set()},
        "unmatched": {"LICENSE_MIT": WINDOWS, "../LICENSE-APACHE": "The Apache terms.\n", "COPYING": ""},
    }),
}
NOTICES = {("further", "3.0.0"): "further\nCopyright 2024 Further Authors\n"}


def entry(name, version="", **fields):
    return notices.StdEntry(name, version, url=f"https://crates.io/crates/{name}/{version}" if version else "", **fields)


STANDARD_LIBRARY = [
    (entry(".", copyright=["The Rust Project Developers (see https://thanks.rust-lang.org)"]),
     ("MIT",), [SHARED], False, False),
    (entry("library/backtrace", copyright=["2014 Alex Example", "2014 Alex Example"]), ("MIT",), [SHARED], False, False),
    (entry("library/std/a.rs, library/std/b_c.rs", copyright=["2016 The Example Authors"]),
     ("MIT", "BSD-2-Clause"), [SHARED, "The BSD terms.\n"], False, False),
    (entry("alpha", "2.0.0", authors="Alpha <alpha@example.org>"), ("MIT",), [ALPHA, "Alpha's notice.\n"], False, False),
    (entry("sgxish", "0.6.1"), ("MPL-2.0",), ["The Mozilla terms.\n"], True, False),
    (entry("std-declared", "0.23.0", expression="MIT/Apache-2.0", authors="Dee"), ("MIT",), ["Dee's terms.\n"], False, True),
    (entry("std-standard", "0.1.0", authors="Eve"), ("MIT",), ["The standard MIT terms.\n"], True, False),
]

COMPONENTS = [
    (Component("Font of the page", "as packed in fonts 1.2", "OFL-1.1", "https://example.org/font(s)", "Font terms.\n",
               notes=("Changed: only the Latin letters are kept.",)), (notices.PROGRAM,)),
    (Component("Music notes", "2.0", "CC-BY-4.0", "https://example.org/notes", "The notes' terms.\n",
               declared_at="https://example.org/notes/about"), (notices.PROGRAM,)),
    (Component("Suffix List", "0a1b", "MPL-2.0", "https://example.org/list/tree/0a1b", "The Mozilla terms.\n"),
     (notices.PROGRAM,)),
    (Component("Unnumbered [C] code", "", "BSD-3-Clause", "https://example.org/c", "C terms.\n"),
     ("alpha 1.0.0", "both 1.2.3")),
]


class NothingBundled:
    components = staticmethod(lambda package, features: [])
    ignored = staticmethod(lambda package: ())
    entry = staticmethod(lambda package: None)


def main():
    selections = {key: notices.LicenseSelection(**picked) for key, (_, picked) in PACKAGES.items()}
    notices.selected_texts = lambda package, *_: selections[package["name"], package["version"]]
    with tempfile.TemporaryDirectory() as scratch:
        graph = notices.Graph()
        for (name, version), (license_field, _) in PACKAGES.items():
            folder = Path(scratch) / f"{name}-{version}"
            folder.mkdir()
            if (name, version) in NOTICES:
                (folder / "NOTICE").write_text(NOTICES[name, version], encoding="utf-8")
            graph.packages[f"{name} {version}"] = {
                "name": name, "version": version, "license": license_field,
                "repository": f"https://github.com/example/{name}",
                "manifest_path": str(folder / "Cargo.toml"),
                "source": "registry+https://github.com/rust-lang/crates.io-index",
            }
            graph.matches[f"{name} {version}"] = [{}]
        written = notices.render("Alfonso", graph, COMPONENTS, set(), [], ("1.99.0", STANDARD_LIBRARY), NothingBundled,
                                 [OWN])
    (Path(__file__).parent / "sample.md").write_bytes(written)


main()

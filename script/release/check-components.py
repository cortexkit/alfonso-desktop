#!/usr/bin/env python3
"""Check that licenses/components.json still covers what our programs carry.

The shared notices action finds Rust libraries and known bundled C code, but
not every font, picture or data file a library or this repository compiles in.
Those parts are written by hand in licenses/components.json. This check
finds such files in every crate that goes into a download, for all
platforms, and fails when one is new, when one listed here is gone, when a
crate an entry follows was updated, or when an entry is missing. Each message
says what to do. Run it from any folder: python3 script/release/check-components.py
"""

import json
import os
import subprocess
import sys
from fnmatch import fnmatchcase
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
PROGRAMS = {"alfonso-desktop", "alfonso-bus-helper", "alfonso-dock-tile", "alfonso-pdf-renderer", "alfonso-page-view", "alfonso-launcher"}
TARGETS = (
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
)
WATCHED = {
    ".ttf", ".otf", ".ttc", ".pfb", ".woff", ".woff2",
    ".png", ".jpg", ".gif", ".webp", ".cur", ".ico", ".rgba", ".icc",
    ".mp3", ".wav", ".ogg", ".mp4", ".webm", ".glb", ".gltf", ".stl",
    ".wasm", ".dat", ".brotli", ".deflate", ".lib", ".a", ".dll", ".so", ".dylib",
}
SKIPPED_FOLDERS = {".git", "target", "tests", "test", "benches", "examples", "testdata", "test-data", "doc", "docs"}

# Needs no manual entry: already covered by the shared action, written by
# CortexKit, or in the library's folder but in none of our programs.
NONE = None
# "<crate> <version>/<path>", or "./<path>" in this repository, with the name
# of its entry. A version is given where the entry's own version follows the
# crate's: updating that crate fails the check until someone has looked at the
# entry, and `updated` below says how.
FILES = {
    "./assets/icon/*": NONE,
    "./assets/windows/Alfonso.manifest": NONE,
    # A picture of the app's own window for the README; no program carries it.
    "./assets/readme/focus.png": NONE,
    "./assets/fonts/source_serif.ttf": "Source Serif 4",
    "./assets/lucide/icons.tsv": "Lucide icons",
    "./assets/signin/apple.svg": "Simple Icons (GitHub and Apple marks)",
    "./assets/signin/github.svg": "Simple Icons (GitHub and Apple marks)",
    # Wikimedia Commons has it as public domain, so there is no license text.
    "./assets/signin/google.svg": NONE,
    "./crates/catalog/src/sign_ins/key_import/bip39-english.txt": "BIP-39 English word list",
    # script/provider-marks.py writes the logos into this file as code.
    "./src/provider_marks.rs": "models.dev provider logos",
    "accesskit 0.25.2/src/lib.rs": "Chromium code in AccessKit",
    "aft-secret-rules 0.74.1/src/scope/public_suffix_list.dat": "Public Suffix List",
    "brotli-decompressor */src/bin/*": NONE,
    # The shared action reads the Unicode notice from the crate's component list.
    "cortexkit-occipital-lang */unicode/README.md": NONE,
    "cortexkit-occipital-lang 0.2.3/licenses/components.json": NONE,
    # The shared action includes the Rust library's MIT license in the notices.
    "cortexkit-tls 0.1.5/LICENSE": NONE,
    "hayro-cmap 0.1.2/assets/cmaps.brotli": "Adobe CMap resources",
    "hayro-font 0.6.0/assets/*.pfb": "PDFium standard fonts (Foxit)",
    "hayro-interpret 0.10.0/assets/CGATS001Compat-v2-micro.icc": "Compact ICC Profiles",
    "hayro-interpret 0.10.0/assets/LAB.icc": "LAB color profile from hayro",
    "hayro-jpeg2000 0.6.0/assets/CGATS001Compat-v2-micro.icc": "Compact ICC Profiles",
    "hayro-jpeg2000 0.6.0/assets/LAB.icc": "LAB color profile from hayro",
    "hayro-jpeg2000 0.6.0/assets/ProPhoto-v2-micro.icc": "Compact ICC Profiles",
    "petgraph */assets/images/*": NONE,
    "psl 2.1.276/data/rules.txt": "Public Suffix List",
    "read-fonts 0.47.0/data/glyphlist.txt": "Adobe Glyph List",
    "rune 0.0.1/assets/Inter-*.ttf": "Inter",
    # Only a web build carries these.
    "rune 0.0.1/assets/IBMPlexMono-Regular.ttf": NONE,
    "rune 0.0.1/assets/web/*": NONE,
    "rune 0.0.1/src/input/cursor/*.png": "Chromium cursors and broken-image icon",
    "rune-highlights 0.0.1/vendor/highlights.wasm": "@pierre/highlights",
    # Rune's `math` feature, which the app leaves off, is what carries these.
    "rune-kit-core 0.0.1/assets/math/*": NONE,
    "rune-kit-core 0.0.1/src/markdown/broken-image.rgba": "Chromium cursors and broken-image icon",
    "sctk-adwaita 0.10.1/src/title/Cantarell-Regular.ttf": "Cantarell",
    "vello_common */assets/*": NONE,
    "wayland-client 0.31.15/wayland.xml": "Wayland core protocol",
    "wayland-protocols 0.32.13/protocols/COPYING": "Wayland protocols",
    "wayland-protocols-plasma 0.3.12/plasma-wayland-protocols/COPYING.LIB": "KDE Plasma blur protocol",
    "webview2-com-sys 0.38.2/*/*": "Microsoft WebView2 loader",
    "windows_*_msvc */lib/*.lib": NONE,
}
# Where the version an entry gives is written, when it isn't the crate's own.
VERSION_IS = {
    "@pierre/highlights": "vendor/README.md in the crate names the npm package's version",
    "Adobe Glyph List": "the head of the file names its table version",
    "Cantarell": "the embedded font's name table names its version and copyright",
    "Chromium code in AccessKit": "the crate's version, with the commit in its .cargo_vcs_info.json for the link; "
                                  "the text is LICENSE.chromium in the AccessKit repository at that commit",
    "Inter": "the embedded font's name table names its version and source commit",
    "Microsoft WebView2 loader": "the crate's CHANGELOG.md names the WebView2 SDK version; "
                                 "the text is LICENSE.txt in that version's NuGet package",
    "Public Suffix List": "the commit of github.com/publicsuffix/list the file was copied from: "
                          "aft-secret-rules names it in its README.md; for psl it is the last commit "
                          "before the crate was published whose rules equal data/rules.txt",
}
SCRIPT = "script/release/check-components.py"


def shipped_crates():
    """The folder of each crate in our programs, by name and version."""
    crates = {}
    for target in TARGETS:
        output = subprocess.run(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target],
            cwd=ROOT, check=True, stdout=subprocess.PIPE,
        ).stdout
        metadata = json.loads(output)
        packages = {package["id"]: package for package in metadata["packages"]}
        nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
        todo = [name for name, package in packages.items() if package["name"] in PROGRAMS]
        seen = set()
        while todo:
            name = todo.pop()
            if name not in seen:
                seen.add(name)
                # A kind of null is an ordinary dependency, not a build or test one.
                todo += [dep["pkg"] for dep in nodes[name]["deps"]
                         if any(kind["kind"] is None for kind in dep["dep_kinds"])]
        for package in (packages[name] for name in seen):
            if package["source"] is not None:
                crates["{name} {version}".format(**package)] = Path(package["manifest_path"]).parent
    return crates


def files_in(folder, prefix):
    for parent, folders, names in os.walk(folder):
        folders[:] = [name for name in folders if name not in SKIPPED_FOLDERS]
        for name in names:
            yield prefix + "/" + (Path(parent) / name).relative_to(folder).as_posix()


def carried_files():
    files = ["./assets/" + path.split("/", 1)[1] for path in files_in(ROOT / "assets", "assets")
             if Path(path).name not in {"README.md", "LICENSE", "VERSION"}]
    watched = set(files)
    files += [pattern for pattern in FILES if pattern.startswith(("./crates/", "./src/")) and (ROOT / pattern).is_file()]
    for name, folder in shipped_crates().items():
        for path in files_in(folder, name):
            files.append(path)
            if Path(path).suffix.lower() in WATCHED:
                watched.add(path)
    return files, watched


def line_of(pattern):
    """Where this file names the pattern, so that a message can point there."""
    lines = Path(__file__).read_text(encoding="utf-8").splitlines()
    return next(number for number, line in enumerate(lines, 1) if line.strip().startswith(json.dumps(pattern) + ":"))


def updated(pattern, name, versions):
    """What to do when a crate whose version an entry follows has been updated."""
    crate, path = pattern.split("/", 1)
    crate, old = crate.split(" ")
    new = " and ".join(sorted(versions))
    where = "line {} of {}".format(line_of(pattern), SCRIPT)
    if name is NONE:
        look = "It has no entry to change."
    else:
        look = (
            'Look at the entry "{}" in licenses/components.json. Compare the license that comes with {} in the '
            "new version with the entry's text_file, and copy the new text over if it differs. Then give the "
            "entry the version and source link of what the crate now carries ({}).".format(
                name, path, VERSION_IS.get(name, "the crate's version")))
    return "{} was {} and is now {}. {} Last, change {} to the new version on {}.".format(
        crate, old, new, look, old, where)


def problems(files, watched, entries):
    """What is wrong and what to do about it; an empty list when every file is accounted for."""
    found = []
    covered = set()

    def matching(pattern):
        # Comparing the start first keeps this quick over some 100,000 paths.
        start = pattern.split("*", 1)[0]
        return {path for path in files if path.startswith(start) and fnmatchcase(path, pattern)}

    for pattern, name in FILES.items():
        matches = matching(pattern)
        if not matches and " " in pattern.split("/", 1)[0]:
            crate, path = pattern.split("/", 1)
            matches = matching(crate.split(" ")[0] + " */" + path)
            if matches:
                found.append(updated(pattern, name, {path.split("/", 1)[0].split(" ")[1] for path in matches}))
        covered |= matches
        if not matches:
            found.append(
                "{} is gone. If our programs no longer carry it, delete line {} of {}{}. If it moved, change "
                "the path there.".format(
                    pattern, line_of(pattern), SCRIPT,
                    "" if name is NONE else
                    ', and when no other line names "{}", its entry in licenses/components.json and its text'.format(name)))
        if name is not NONE and name not in entries:
            found.append(
                'licenses/components.json has no entry named "{}", which line {} of {} says {} belongs to. Restore '
                "the entry, or give the line the entry's new name.".format(name, line_of(pattern), SCRIPT, pattern))
    for path in sorted(watched - covered):
        found.append(
            "{} is new, and nothing says what it is. If someone else made it and our programs carry it, put its "
            "license text under licenses/, add an entry to licenses/components.json, and name that entry on a new "
            "line for the file in FILES in {}. If it is ours, or in none of our programs, give the new line "
            "NONE.".format(path, SCRIPT))
    return found


def main():
    entries = {entry["name"] for entry in json.loads((ROOT / "licenses/components.json").read_text(encoding="utf-8"))}
    files, watched = carried_files()
    found = problems(files, watched, entries)
    if found:
        print("\n\n".join(found), file=sys.stderr)
        return 1
    print("{} files accounted for by {} entries".format(len(watched), len(entries)))
    return 0


if __name__ == "__main__":
    sys.exit(main())

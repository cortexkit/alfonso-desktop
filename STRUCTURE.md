# Codebase structure

The directories. `docs/where.md` names the files of each feature; to find a symbol, search the code. `ARCHITECTURE.md` explains how the parts work together.

```text
src/              the app, a library drawn with Rune (the crate `alfonso-desktop`)
  lib.rs          startup, the root view, app-wide keys, the table of scenes
  state.rs, state/        everything the windows show; state/window/ is one window's own
  source.rs, source/      reads, watches and gated writes, one file or folder per area
  area.rs         what an area, a part above this library, gives the rest
  shell.rs, rail/, holder.rs, pages.rs   the frame: title bar, rail, a page's splits and panes
  panes/, chat/, dialog/, magic_context/  one file or folder per pane, dialog or place
  gate.rs         tells the input gate what was pressed
  ui/, palette.rs, theme.rs, icons.rs     shared controls and the look
  module_health/  the pages for a daemon that doesn't run or doesn't take this copy
  screen_tests/   tests that drive whole windows without a screen
  test_support/   what they share with the tests of the crates above (feature `test-support`)
crates/
  program/        the program `alfonso-desktop`, the library with its areas; tests of all of it
  ui-backup/      the page Backup & Restore, an area above the library
  wire/           the daemon connection, every reply's reader, the input gate; no pages
  analytics/, settings/, catalog/   the page rules of those areas
  core/           the rules of every other page; passes the crates above on under their paths
  approval-key/, fed/               this computer's approval key; pairing with other computers
  page-view/      a Fonso's HTML page in the system web view, and its Linux program
  pdf-wire/, pdf-renderer/, pdf-client/   PDF previews in a program of their own
  drag-carrier/   the native drag from the macOS permission card
  bus-helper/, launcher/, older-glibc/, dock-tile/, own-files/, open-with/   system parts
  design-check/   compares screenshots with approved pictures
fixtures/         recorded replies of CortexKit's modules, and the app's own samples
assets/icon/      the app icon in each system's format
examples/         probes run by hand against the real daemon
script/           build, bundle, scenes, gate, guard proofs; release/ packs the archives
docs/             the details of each area
.cortexkit/       WORKER.md and the release notes are tracked; the rest is local
```

## Where to add new code

- **A daemon operation:** a variant in `Op` (`crates/wire/src/wire/mod.rs`) with its module and wire name; its types, decoder and rules in `crates/wire/src/wire/<module>.rs`; then a source in `src/source/`. Pin the producer's tagged samples in `fixtures/<tag>/` with a note of the tag, and decode them in a test.
- **A pane:** a `Component` in `crates/core/src/views/component.rs`, its rules in `crates/core/src/panes/` or its area's crate, its drawing and keys in `src/panes/` or its area's crate, `crates/ui-*`.
- **A key:** app-wide in `src/lib.rs`, a pane's own in its handler; the hints in `crates/core/src/window_keys.rs` and `pane_keys.rs`. The matching pointer action goes into `crates/core/src/menus.rs`.
- **A write:** through `src/gate.rs`, never a bare click handler, with its entry in `docs/writes.md`.
- **A rule:** in `wire` when it says what a reply means or when to read again, in `core` or the area's crate when it says what a page shows. A rule that two areas need goes into the first crate both can use, never into a copy.
- **A saved file:** in the list in `src/state/saved_files.rs` and in `docs/where.md`.
- **A change to Rune:** in CortexKit's fork; every Rune `rev` in `Cargo.toml` moves together.

## Conventions

- Tests of rules sit beside the code; window tests in per-file modules and `src/screen_tests/`, compiled by area: `ALFONSO_TESTS="settings catalog" cargo test -p alfonso-desktop --lib -- <names>`. `build.rs` lists the areas; `docs/where.md` says how a test file names its own. An area above the library is tested alone: `cargo test -p alfonso-ui-backup`.
- Hand-written source files stay under 5,000 lines, tests not counted (`script/file-sizes`).
- Comments explain why, for a reader who has none of the history.

# Working in alfonso-desktop

This file is for the AI agents that CortexKit's maintainers run on this repository,
with CortexKit's own build servers. If you want to change the app, read
[CONTRIBUTING.md](../CONTRIBUTING.md); nothing here is asked of you.

Standing rules for a worker in this repository. The head is the agent that launched
you. Work listed under Pre-approved needs no question to the head; work listed under
Comes to the head needs its answer before you do it.

## The app

A Rust desktop app for macOS, Windows and Linux alike, drawn with the Rune UI
framework from CortexKit's fork (`github.com/cortexkit/rune`, pinned by commit in
`Cargo.toml`). One Cargo workspace:

- `alfonso-chat` comes from `cortexkit/alfonso-rules`, pinned in `Cargo.toml`.
  All Alfonso apps use the same chat rules, from replies to rows.
  `crates/wire` passes its modules on under `alfonso_wire::wire::transcript` and
  beside it, and `src/chat/` draws the rows.
- `crates/wire` (`alfonso-wire`) is the daemon side, with no UI and no pages: the
  connection, every module's requests and decoders (`crates/wire/src/wire/`), the
  model, and the input gate. It never uses a page: what a reply means is decided
  here.
- `crates/core` (`alfonso-core`) has no UI either: the rules of what each pane shows
  (`crates/core/src/panes/`), in which words. It passes the daemon side's modules on,
  so `alfonso_core::wire::…` and `crate::wire::…` still name them. Tests of a reply
  that check a page's words are in `crates/core/src/below/`.
- `crates/analytics`, `crates/settings` and `crates/catalog` are page rules like core's,
  one large area each, between those two. Core passes them on, too. Each uses only the
  ones before it, in this order.
  A rule belongs in one of these six crates, tested without a window. `cargo test
  --locked -p alfonso-settings` tests one area alone.
- `src/` is the app: `state.rs` is everything the window shows, `source/` runs
  core's calls and hands the answers to the window, `shell.rs`, `rail.rs` and
  `holder.rs` draw the frame and lay out a page's panes, `panes/` and `chat/` draw
  one component each, `dialog/` the dialogs, `gate.rs` reports presses to the input
  gate.

`ARCHITECTURE.md` says how the parts work together; `STRUCTURE.md` is the map. Both
stay short: a detail of one part goes into the comment beside its code or into the
document for its area in `docs/`, never into these two.

## Build and test

- Builds, tests and checks run on the build servers, never on this computer: a
  person works on it, and every compile, `cargo fmt --all` or `script/gate` here
  takes processor time from them. What stays here is editing, reading, Git, and
  formatting the files you changed, `rustfmt --edition 2024 <files>`. The bash tool's
  `runon: "linux,8c"` runs a job there on a snapshot of your checkout, tracked and
  untracked files but never git-ignored ones. Keep a job's own script in an
  untracked folder you make at the checkout's root, and delete it before you
  deliver.
  Ask for the smallest job that does the work, and under an hour (`timeout:
  3400000`): `linux,2c,8gb,net` for the rule crates and pictures, and
  `linux,2c,10gb,net` for the window's own tests, whose build alone needs more than
  8 GB (8.6 measured). A larger or longer job waits much longer. Build servers are
  scarce: run only what your change needs, never run a red job again without a
  change, and end a job whose result you no longer need. One job for a checkout at a
  time, and end one whose code you've changed since. A job that waits half an hour
  keeps its place; ending it and asking again puts you at the end. Start it with
  `export CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0`,
  and with `CARGO_BUILD_JOBS=1` for the window's tests: two large crates compiled at
  once fill the memory. `ALFONSO_TESTS` takes only the areas that `build.rs` lists.
  Each step (tests, clippy, a program for pictures) compiles the large crates again in
  its own form, so leave out every step your change doesn't need.
- Before delivering, remove temporary files and commit the tested change on
  your private branch. Run `script/gate --fast` from that clean commit as a job of its own,
  `runon: "linux,2c,4gb"` (formatting, the lockfile, file sizes, the `.cortexkit`
  tracking check and the privacy check: about three minutes). Staging alone
  is not enough: the server's Git index starts at the last commit. If a fix
  changes that commit, run the gate on the new commit before delivering.
  Run the focused checks in one Linux job that
  starts with `set -eo pipefail`, each check on its own line and none piped through
  `tail` or `head`:
  - the pictures your brief asks for, first, so that they come back whatever follows
  - `cargo test --locked -p <each crate under crates/ you changed> -- <filter>`
  - `cargo clippy --locked -p alfonso-desktop --lib -- -D warnings`
- Run the window tests you wrote or touched once, at the end, in that same Linux job,
  with only the areas they stand in:
  `ALFONSO_TESTS="settings catalog" cargo test --locked -p alfonso-desktop --lib -- <names>`
  (`build.rs` lists the areas; `linux,8c,12gb` holds up to two of them). Never build
  them without `ALFONSO_TESTS`: all of them together need 13 GB and most of an hour,
  which the servers can't give to every worker. The head runs them all once for
  everything that's joined. A new test file of a large area names its area as its
  neighbours do. Say in your report which window tests ran.
- Never run the full `script/gate`, and run the whole suite only where your brief
  asks for it by name, once, at the end. The head runs the gate over several merged
  deliveries. A test that fails and looks unrelated: rerun that one test by name on
  the base commit, never the suite.
- A new field in `Data`, `App` or `WindowState`, and a new saved file, belong to lists that
  only their own tests check: add `shown_fields saved_files` to the names of a window run,
  with `ALFONSO_TESTS="none"` if you run no other window test.
- A change that touches a pane Rune keeps between frames runs its window tests once more
  with `CARGO_PROFILE_TEST_DEBUG_ASSERTIONS=false`: with those checks on, Rune draws every
  kept pane again to compare it, so a draw that does work besides drawing shows its fault
  only without them. Never build with `--release` for that: it takes most of an hour. Name
  the pane in the report.
- A fix comes with a test that fails without it. You needn't prove that by undoing
  the fix; `script/red` does it where a brief asks for it by name.
- A window test waits for the state it expects (for example, until both picked
  photos show as tiles in the field), with a time limit, never for "no work
  running". Rune delivers a dropped file, and a
  file dialog's answer, one frame late.
- Pictures: `bash script/try.sh [WIDTHxHEIGHT] [scene ...]` draws scenes with no
  window into `out/`. To compare before and after, compare decoded pixels, never
  the PNG files' bytes. Look at every picture you deliver. Drawing every scene
  takes longer than a build job's 30 minutes, so name the scenes your change can
  reach and compare those, listing them in your report; the head compares every
  scene once over the batch your work lands in.
- A Linux check that has waited 15 minutes for 4 CPUs may move to `linux,2c` without
  asking; cancel the queued one once the smaller one starts.

## Pre-approved

- Vendoring a module's tagged samples into `fixtures/`, byte for byte, after checking
  them against the producer's `SHA256SUMS`, with a fixtures README naming the tag and
  commit. Never edit a sample.
- Adding an icon the way `script/icons.py` generates `src/icons.rs`.
- Test seams: a function taking its call or its clock as an argument, so a test can
  play back recorded replies. Also updating a test whose text a change deliberately
  rewrites.
- Making a helper in another pane's file `pub(super)` with no other change; list it
  in your report.
- `cargo fmt` with the repository's `rustfmt.toml`.

## Rules that bite

- Every write the person makes goes through the input gate (`src/gate.rs` over
  `alfonso_core::gate`; read both, and the control's entry in `docs/writes.md`). A press authorises exactly the operation core names for it, once. Nothing
  is ever sent again by the app on its own.
- A window a script drives, or one drawn with no window, sends nothing and saves
  nothing. Add no way round that, in tests or scenes either: a script or a picture
  must never be able to act for a person.
- Absent is not zero. A size or count a module doesn't give shows a dash, never 0,
  and an empty list is never shown before a read has answered.
- Before decoding a module's live reply, check whether it is bare or wrapped in
  `{"result": …}`; samples and live replies have differed. Test the live shape.
- A draw only reads the app (`&App`). Where a read depends on what was drawn (which
  rows are in sight), the pane records that at draw and calls `wake_for_poll`; the
  app's poll step starts the read. Write a value only when it differs from the one
  held: a write marks every pane that reads it to be built again.
- A window at rest draws no frame. Add no timer that asks for frames while nothing
  changes. Words that change with the clock (an age, a countdown) take the model's
  clock, which one tick a minute moves; a pane adds no clock of its own.
- No animation: the app turns Rune's default motion off; add none.
- A long list builds only the rows near sight. A page stays under the mounted
  element budget (`src/screen_tests/mounted_budget.rs`).
- Every border takes layout room: `.border_layout()` with every `.border(..)`.
- A row whose text gives way (`.truncate()`) must itself be allowed to narrow
  (`.min_w(0.).shrink()`), or what stands at the row's end is pushed out of sight.
  Draw one scene with long words in every place a name or a title goes, and look
  at it.
- Colours come from `Palette` and the kit made from it, never from a pane's own mix.
- Everything a pointer can do, a key does. Every control has a role and a spoken
  label.
- The app never takes focus from another app on its own.
- Text the person reads is plain: no internal names, ids or jargon.
- Comments explain why, for a reader who has none of your brief: no task names, no
  "this job", and no word of the app's own without saying what it is.

## Comes to the head

Wording and layout the person sees, new dependencies, any new request to a module,
a change to Rune itself (it is a patch of the fork, which the head decides), and
anything touching the input gate, the app's name, bundle id or signing, or how the
app connects to the daemon.

## Reports

A report goes in `.cortexkit/internal-docs/research/<name>/report.md`, with pictures
beside it. Git ignores it; never commit or force-add it. It travels with your
delivery. Keep the folder small: of a before-and-after comparison keep the table of
results, one contact sheet and the pictures that differ.

`.cortexkit/prefrontal.jsonc`, if it shows as untracked in your checkout, is the
head's settings file. Leave it as it is, and don't ask or report about it.

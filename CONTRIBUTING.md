# Contributing to Alfonso Desktop

`ARCHITECTURE.md` explains how the app works, `STRUCTURE.md` where things are, and `docs/` has the details of each area. Read the first before a
change that is more than a small fix.

## Agree the design first

A change in what the app does or shows needs an issue that a maintainer has labelled `design-approved`
before its pull request can be reviewed or merged. The `Design gate` check enforces it: write
`Approved issue: #<number>` (or `Refs #<number>`) in the pull request's description. A maintainer can
label a pull request `trivial` when there is no design to agree, such as a typo.

Screens and words are designed as a whole. For a change that a person sees, the issue shows a picture
from the app: `script/try.sh` draws any scene without a window.

## Rules every change keeps

- **Windows, Linux and macOS alike.** A feature that can't exist on one of them says so in the app.
  The macOS app has packages for Apple silicon and Intel. Alfonso Setup for Intel
  will follow when CortexKit has an Intel release.
- **Everything works from the keyboard,** and every control has a role and a label for screen readers.
- **The app never guesses.** What a module didn't say shows as unknown, never as zero or as an empty list.
- **Every write passes the input gate** (`src/gate.rs`, with its rules in
  `crates/wire/src/gate.rs`). A click handler never sends anything directly.
- **Rules live in the crates under `crates/`,** tested without a window; `src/` draws and sends. `STRUCTURE.md`
  says which crate has what.
- **Samples hold nothing private.** Invent people, text and accounts. A module's
  own samples may be recorded from its test chats; their text is replaced before
  they come here. In the older sets every letter of a chat is an x.
  `script/check-public-tree.py` finds the common mistakes.
- **Samples in `fixtures/` that carry a module's tag are copies,** byte for byte. Never edit one; the
  module's repository makes a new version.
- **Comments give the reason,** for a reader who wasn't there.

## Build and test

You need the stable Rust toolchain with `rustfmt` and `clippy`. Every dependency comes from crates.io or
from the public Rune fork named in `Cargo.toml`. `README.md` lists the packages Linux needs.

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --no-default-features -- -D warnings
cargo test --locked
script/source-checks
```

The tests draw the app's screens without a window, which needs a graphics device; on Linux a software
Vulkan driver is enough. All of the window's tests in one program take about 15 GB of memory to build.
On a computer with less, run `cargo test --locked --workspace --exclude alfonso-desktop --exclude alfonso-program --exclude 'alfonso-ui-*'` and
`script/window-tests`, which builds them one area at a time. CI runs clippy and the tests on all three systems,
the tests of the crates also on an Intel Mac, and formatting, the second clippy and `script/source-checks` on Linux.
The window tests run in five parts on Linux and Windows: `script/window-tests --part 2` repeats the second.
On GitHub's Macs, the same parts run without the large test areas. The Intel window tests run for release
branches only. The maintainers run every area on a Mac before a change goes in. `script/gate`
is their way to run them on CortexKit's build servers; you don't need it.

A bug fix comes with a test that fails without the fix.

## Commits

- Use your GitHub no-reply address, not a personal or work address.
- Keep local paths, computer names and personal details out of tracked files.
- Say why in the message. Don't use words that close an issue: maintainers close it when the fix ships.

## Security

Don't open a public issue for a vulnerability. Follow [SECURITY.md](SECURITY.md).

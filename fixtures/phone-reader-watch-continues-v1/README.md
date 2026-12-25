# Occipital's samples of a watch that goes on after a rewrite

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-watch-continues-v1/` at
the tag `phone-reader-watch-continues-v1` (commit
`7c8d0e6c6399be4b1237cbfe03d684375da92a11`). Every file matches the folder's
`SHA256SUMS`, whose own sha256 is
`a778e78a18ae396b1bab6e3ce3f321e31f7640d0ed8ea6a6f29c522bee032ede`.
Occipital's own README, which says what each file shows and how a watch moves
its claim after each kind of notice, is `OCCI-README.md`.

One transcript watch sends a `diverged` notice and then, with no new request,
a `matched` one. Each notice names in `answers` the claim it was computed
against. The app keeps a watch open after every notice it can apply, and
`crates/wire/src/wire/transcript.rs` tests on these files that what the app
holds after each notice is the claim the next notice answers.

The app does not read `answers` while it runs.

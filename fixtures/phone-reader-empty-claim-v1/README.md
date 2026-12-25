# Watching a chat that has no messages yet

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-empty-claim-v1/`, at the
annotated tag `occipital-reader-samples-v1` (tag object
`8496f7f8993badd0cc417cac7ee3d15d7adfb8a2`, commit
`0bc1e90c853cb1175c0216d4711c1e6b25f8ffff`). Every file matches the
`SHA256SUMS` beside it, whose own sha256 the tag message lists:

    81fe856d75711c49be34b3b8985d4ab5c610e8ab6033bc204773928963ba56fd  phone-reader-empty-claim-v1/SHA256SUMS

A watch needs a claim, and a claim usually names messages the app holds. A
chat with none can still be watched by claiming only the version of the
empty page the app read: `claim: {heldVersion}`. While the chat stays empty
at that version, a read answers `{unchanged: true}` and a watch sends
nothing. Once the first message lands, or the version changes, both answer
`cursor_expired` with the newest page as `resync`. A reader that doesn't
accept the claim refuses it `invalid_claim`.

Occipital served these replies from a test Broca session. Each `.json` is
the reply as an app receives it (a read's `{"result": …}`, a watch's notice
body), and each `.request.json` the request that produced it:

- `01-empty-page`: the newest page of a chat that never had a message. It
  has no messages, `emptyReason: "empty"`, and the `version` the app claims.
- `02-empty-claim-unchanged`: a read with that claim while the chat is still
  empty: `unchanged: true`.
- `03-empty-claim-watch-first-message`: a watch opened with that claim. Its
  first notice came after the person's first message: `cursor_expired`,
  with the newest page as `resync`.
- `04-empty-claim-first-message`: the `02` read sent again after that
  message, with the same answer as `03`.

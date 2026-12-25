# The notices that rode a chat's tool calls

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-notices-v1/`, at the
annotated tag `phone-reader-notices-v1` (tag object
`a24a6d4570cfa9ab6179c0ac65e5b4aa67f295e0`, commit
`386e08f1cf582a9a64044932d46e752d2654f0e5`). Every JSON file matches the
`SHA256SUMS` beside it, whose own sha256 is
`b1723548a111f697c073c9ded0c19c95b0a22e2766ebd2014e74eceef6c8b580`.

A notice is a module's message to the agent, such as a Magic Context reminder
or core's status line. A runner can deliver one with the next tool result
instead of as a message of its own, so it has no transcript entry and is read
beside the page. Occipital served the set from a test OpenCode 2 session on
Thalamus's runner holding one reply with three `bash` calls. The text is
invented.

`NN-*.request.json` is what the app sends and `NN-*.json` is what it gets:

| Files | What they show |
| --- | --- |
| `01-page` | The newest page. Each tool part carries its `callKey`; no notice is on the page. |
| `02-notices` | The notices of the three calls: one on `ck_one`, two from different modules on `ck_two` (one from a module with no name the app knows), none yet on `ck_three`, which is left out. |
| `03-notices-watch-open` | The watch's first notice, `{callKeys: []}`: it listens, so a read after it misses nothing. |
| `04-notices-watch-hint` | The watch naming `ck_three` once a notice rode it. A hint carries no text. |
| `05-notices-after-hint` | The read of `ck_three` after the hint. |

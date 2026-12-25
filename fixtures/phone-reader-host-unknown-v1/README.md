# A chat whose program the runner lost touch with

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-host-unknown-v1/`, at
the annotated tag `phone-reader-host-unknown-v1` (tag object
`da2fbd81dde5f95f4d9594d417584ccab01c7b3f`, commit
`fd4074daa620ef7057db969be154701273bde45b`). Every JSON file matches the
`SHA256SUMS` beside it, whose own sha256 is
`3cde140fe4d10fc18b6009c66a1c4d7d236f55c81ed3ff7f7db5d71781b5f33f`.

A runner that keeps a chat's run alive across its own restarts says
`host: "unknown"` while it can't tell whether the program running the chat is
still alive. Occipital passes it on as `host` on `session.details`, on the
newest page and on claim answers that carry the session's facts. The run stays
`active` and `busy`, but nothing new arrives until the program is found; Stop
ends the run. Any value means the program isn't known to be alive. Once it is
found, or the run ends, the member is absent, under the same page `version`
with a new `activityToken`.

`<name>.json` is the reply body and `<name>.request.json` the request.

- `01-details-host-unknown`, `03-details-host-found`: `session.details` while
  the program is lost, and once it is found. The desktop doesn't read
  `session.details`; they are kept with the set.
- `02-newest-page-host-unknown`: the newest page while the program is lost.
- `04-newest-page-host-found`: the newest page once it is found: the same
  `version`, no `host`.

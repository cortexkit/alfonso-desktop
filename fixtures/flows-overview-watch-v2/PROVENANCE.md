# The automations list, sent as changes

Automations' own recordings (basal, in this repository's file names) of
`flow.overview_watch` with `changes` and of `flow.overview` with
`only_removed`, at tag `flows-overview-watch-v2` (commit `7c359668`).
`README.md`, `SHA256SUMS` and the frames are the producer's,
byte for byte.

- sha256 of `SHA256SUMS`: `649e31b8fce4bfb282ef31b68331768a8432946afdb34e988c67f696574fc338`
- sha256 of the producer's `README.md`, which `SHA256SUMS` doesn't list:
  `3913a885029282ef4bb4a298db648f17584621b8a86cd26c7f2c239ab425f45a`

Read by the tests of the overview watch
(`crates/wire/src/wire/flows/watch/tests.rs`). The frames without `changes`
are in `flows-phone-v1/overview-watch.json`. Once basal tags these
recordings, copy them again from that tag and remove this folder.

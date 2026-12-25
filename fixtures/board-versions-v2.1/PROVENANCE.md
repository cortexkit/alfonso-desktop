# Where these samples come from

Copied byte for byte from prefrontal's `test-vectors/board-versions-v2.1/` at
tag `board-versions-v2.1` (tag object
`f575b7a3e23bfd6916de3a799589a3fd7b217b1e`, commit
`597d74812b9ea44b061a299e4a54345b61b01fce`).

All eleven JSON files match the `SHA256SUMS` beside them. That file's own
SHA-256 is
`4cead9d8882cf24707dc05198f9ae5e0be1f70ffa71065c710f52f6b32b93e51`, which
is also what `shasum -a 256 test-vectors/board-versions-v2.1/SHA256SUMS`
prints in prefrontal's repository at that tag.

`README.md` is prefrontal's own description of the set, copied with it; it is
not listed in `SHA256SUMS`.

The older set, `fixtures/board-versions-v2/`, stays: this revision is
additive, and replies that select a board by session are still served.

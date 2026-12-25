# Desktop fixture pin

The producer's README.md and samples were copied byte for byte from Magic
Context commit `1d490bfb6810bf08351f40466a26db8cea3ffa01` (not tagged),
directory `crates/mc-module/testdata/mc-app-read-samples-v27/`.

SHA-256 of the producer's `SHA256SUMS`:
`f3dfb5f30e63c86ed5baf510cf05dd76adf4e8afdd1fb49d5f0193fea94595fe`.
All sample checksums were verified with `shasum -a 256 -c SHA256SUMS`.

Additive over v26, which stays pinned beside it: every `sessions.page` row
gains `note_count` (0 when the chat has no notes), and every `dreamer.status`
task may carry `title` and `description`, left out for a task kind the build
has no words for.

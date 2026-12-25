# Desktop fixture pin

The producer's README.md and samples were copied byte for byte from Magic
Context commit `42de313b9e02f328bd664ff0d307cdaab8e73811`, directory
`crates/mc-module/testdata/mc-app-read-samples-v28/`.

SHA-256 of the producer's `SHA256SUMS`:
`c501055de04923179526d7d016da85b1c554f2786b5b622e2802bd69dfe8c950`.
All sample checksums were verified with `shasum -a 256 -c SHA256SUMS`.

Additive over v27, which stays pinned beside it: `facts.page` takes an
optional `session` filter and a fact row names its chat when exactly one chat
produced it; `dreamer.run` gains `changed_memories`, each with an optional
`action` and, on a merge, `into`.

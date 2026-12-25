# Desktop fixture pin

The producer's README.md and samples were copied byte for byte from Magic
Context commit `c2c531a24ac71369558235e4c03f5fc34d90e71e`, directory
`crates/mc-module/testdata/mc-app-read-samples-v29/`.

SHA-256 of the producer's `SHA256SUMS`:
`bd4ee66f10023a3beadcd33e2b27ea75fbefaa733390c0a078f5254b8a048f1f`.
All sample checksums were verified with `shasum -a 256 -c SHA256SUMS`.

Additive over v28, which stays pinned beside it: `dreamer.run` adds an
optional `kind` and a user-facing `summary` to not-applied proposals, while
keeping the diagnostic `reason`. The example run shows every kind and a
proposal with neither new field.

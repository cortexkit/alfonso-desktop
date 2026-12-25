# Desktop fixture pin

The producer's README.md and samples were copied byte for byte from Magic
Context's tag `mc-app-read-samples-v30` (commit
`ce8a7c60451a7d7645d3da48b1c37bc2347c74eb`), directory
`crates/mc-module/testdata/mc-app-read-samples-v30/`.

SHA-256 of the producer's `SHA256SUMS`:
`7819014cab192513878c3aa2b38018fd815e99e47fbdc93273bd4359c2eb5630`.
All sample checksums were verified with `shasum -a 256 -c SHA256SUMS`.

Additive over v29, which stays pinned beside it: `dreamer.status` adds
`included`, whether the effective `dreamer.projects` setting covers the
project. A project outside the list answers `included: false` with no tasks;
a listed project that has no tasks yet answers `included: true` with none.

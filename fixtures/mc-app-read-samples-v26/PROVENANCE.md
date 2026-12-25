# Desktop fixture pin

The producer's README.md and samples were copied byte for byte from Magic
Context tag `mc-app-read-samples-v26`, commit
`71bfe202ce05d253ba63fada7178cd646ec7abd5`, directory
`crates/mc-module/testdata/mc-app-read-samples-v26/`.

SHA-256 of the producer's `SHA256SUMS`:
`3d4b8e1b0ae7eea04b529f92b8695b4d6dd546c4502712d9f1af94ffac72ff62`.
All 132 sample checksums were verified with `shasum -a 256 -c SHA256SUMS`.

Compared with v25, which this set replaces here, every sample v25 held is the
same bytes. Ten samples are new: `meta-memory-pack-<state>.json` of
`session_data.read`'s `meta` section and `memories-stats-memory-pack-<state>.json`
of `memories.stats`, for the states `chosen`, `unresolved`, `conflict`,
`blocked` and `unavailable`. Both replies gain a `memory_packs` member,
`{"project": {"state", "name"?, "version"?, "reason"?}}`, which says whether
the project's memory pack is in use. Only `chosen` means it is; every other
state, and any state the app does not know, means it is not. The member can
later hold other entries beside `project`, which a reader ignores.

The desktop shows nothing of `memory_packs` yet. A test reads each `meta`
sample whole, so the member's arrival cannot break the session's other
figures. The five `memories.stats` samples are pinned for the Memories pane.

`README-v25.md` and `README-v24.md` are the producer's READMEs of the two sets
before this one, each copied byte for byte from this folder's earlier pin. The
v26 README points to v25's for the samples that set added (memory sharing), and
v25's points to v24's (stretch items, and parts never sent to the model).
Their links `../mc-app-read-samples-v25/README.md` and
`../mc-app-read-samples-v24/README.md` have no target here.

# Provenance

- Repository: `cortexkit/subconscious`
- Tag: `ck-hub-join-stream-v1-v1.0` (commit `9a11a5ad8e8f49355b02ba08629eb6b89bba9df7`)
- For: what `ck hub join --stream` prints. Every name in it is invented. The wire contract
that the README links to stays in the producer's repository. Read by the tests of
`crates/wire/src/setup/join.rs`, `crates/core/src/panes/computers/main_computer.rs` and
`src/panes/computers/main_computer.rs`.

Every file but this one is the producer's, byte for byte. `SHA256SUMS` is the producer's
manifest, and `crates/core/tests/pin_checksums.rs` pins it.

# Provenance

- Repository: `cortexkit/subconscious`
- Tag: `ck-stack-v1-v1.3` (commit `8b59be09e2be42b68c2ca647dc3681c071903d05`)
- For: what `ck stack status --json` (`ck.stack.status/v1`) and `ck stack start --json`
(`ck.stack.result/v1`) print, with the exit code of each run in the `.exit` file.

Every file but this one is the producer's, byte for byte. `SHA256SUMS` is the producer's
manifest, and `crates/core/tests/pin_checksums.rs` pins it.

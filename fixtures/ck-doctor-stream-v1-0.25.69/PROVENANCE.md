# Where these samples come from

The `ck doctor` sample streams of CortexKit 0.25.69 (contract: `docs/ck-json.md`
in that repository, section `ck.doctor.event/v1`). Their `SHA256SUMS` lists each
mode's own manifest as well as the recordings. The READMEs describe each case,
including a module finding's explanation and commands in `check/module-advice`.
An earlier tagged set is tested beside this one.

- Repository: `cortexkit/subconscious`, folder `vectors/ck-doctor-stream-v1/`
- Tag: `subc-core-v0.25.69` (commit `1873219f3e96731a524d5b4258d8f1ee584891e0`)
- SHA-256 of `SHA256SUMS`: `061381c8281a813fc1ae33cdf2270714c22e3de9604095a24b1fcb7c09ab9e75`

Every file but this one is the producer's, byte for byte. `SHA256SUMS` is the
producer's manifest, and `crates/core/tests/pin_checksums.rs` pins it.

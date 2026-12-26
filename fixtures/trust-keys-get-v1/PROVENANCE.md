# Provenance

- Repository: `cortexkit/subconscious`
- Tag: `trust-keys-get-v1-v1.0` (commit `ea6764ed6cde771e425f9231cd310580d1f43902`)
- For: `trust.keys_get`, with which a program asks the CortexKit service for CortexKit's
signed list of signing keys. The key the samples are signed with is a public test key,
which must never become the root key in `crates/fed/src/signing_keys.rs`. The README's
link is relative to the producer's repository.

Every file but this one is the producer's, byte for byte. `SHA256SUMS` is the producer's
manifest, and `crates/core/tests/pin_checksums.rs` pins it.

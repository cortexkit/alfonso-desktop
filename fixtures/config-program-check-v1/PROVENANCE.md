# Samples of the check of new program files

These are the recordings from `vectors/config-program-check-v1` at the
Subconscious tag `config-program-check-v1-v1.0`, commit `0bbd2c2f9`.
`crates/core/tests/pin_checksums.rs` verifies the published SHA-256 manifest,
which lists the 6 JSON samples and not `README.md`; `README.md`'s digest is
pinned in the same test's `archived` list.

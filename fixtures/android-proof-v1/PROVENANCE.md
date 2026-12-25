# Provenance

Copied byte for byte from `cortexkit/callosum`, `test-vectors/android-proof-v1/`:

- Annotated tag: `android-proof-vectors-v1.0`
- Tag object: `4aa452bb5ab549c19b27602ddb478f81c6b8e7a3`
- Commit: `7633fe72348f6151be479c1ab94a40daf26a31ba`

Only `README.md` and `devices-rows.json` are here, with the digests
`crates/core/tests/pin_checksums.rs` checks. The other files of the set are
frames between a phone and a computer, and the phone's own read, which
`fixtures/android-proof-v1.1` replaces; this app reads neither.

Used by the tests of Add a phone: a phone's row in the device list, one for
each state of its proof.

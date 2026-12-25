# Provenance

Copied byte for byte from Claustrum's
`crates/credentials-module/tests/fixtures/recovery-passkey-phone-v2/`
at commit `3c944e064bf5285a2445f8964fa3f62892bf13e3`. The sample version is
phone passkey recovery wire v2.

`SHA256SUMS` is the producer's and checks the 25 JSON files. The separate
checksums for `README.md` and `live.rs` in `crates/core/tests/pin_checksums.rs`
come from the `git archive` export at that commit, not a producer manifest.

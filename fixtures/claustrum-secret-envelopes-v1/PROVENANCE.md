# Provenance

Copied byte for byte from Claustrum's `crates/credentials-core/tests/vectors/`
at commit `3c944e064bf5285a2445f8964fa3f62892bf13e3`. There is no single owner
version for the whole directory: the root includes `secret-approval-v1`,
`secret-approval-v2` and `secret-approval-resend-v1`, and subdirectories have
their own versions. `claustrum-secret-envelopes-v1` is the desktop pin name.

There is no top-level `SHA256SUMS`. The eleven named and nested checksum files
are the producer's and cover 65 files. The other fifteen files' checksums in
`crates/core/tests/pin_checksums.rs` come from the `git archive` export at that
commit, not a producer manifest.

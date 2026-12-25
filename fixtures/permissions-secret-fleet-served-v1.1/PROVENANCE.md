# Provenance

Copied byte for byte from the Approvals repository, `cortexkit/cingulate`,
at tag `permissions-secret-fleet-served-v1.1` (tag object `d04139e2`, commit
`2c02d25`). Approvals produced the Permissions replies by replaying the
Credential Vault recordings in `inputs/`.
`shasum -a 256 -c SHA256SUMS` passed in this folder and in `inputs/` before
the copy. `SHA256SUMS` has SHA-256
`8da26f486394542a5de1ce2f6e38b97cef962ba9d3496cd8079acd77ef4bd0a5` and
`inputs/SHA256SUMS` has SHA-256
`243c57bfe1d486d86ccb54e80923689ce4f2bb2aba7ce411c54651e2a4d02461`;
`crates/core/tests/pin_checksums.rs` pins both.

The non-home grant names a machine ID different from the member fingerprint.

# Provenance

Credential Vault (Claustrum) handler recordings of trusted Desktop approvals
on this computer, supplied before a tag or commit was named.

This supersedes `desktop-fleet-local-v1.1` (tag object `2715c206`, commit
`4ceeb2626787b41e00b55e771f39b014ba8c06e4`). Only the worker card's statement
deadline changed, from ten minutes to a day; the new statement bytes also
appear in its approval envelope. The time of approval and the Once grant's
end are unchanged.

The README, manifest and cases are copied byte for byte.
`crates/core/tests/pin_checksums.rs` pins the README and manifest and checks
the cases against the producer's manifest.

**Tagged since:** `v0.7.0` of `claustrum` (commit `ea9b017f05df147ef3bbf9bdfec4cc16a46d679a`), folder `crates/credentials-module/tests/fixtures/desktop-fleet-local-v1.1/`. Every file of the
producer here is the tag's, byte for byte; what the lines above say about a missing tag is history.

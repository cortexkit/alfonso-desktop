# Provenance

Copied byte for byte from Claustrum's
`crates/credentials-module/tests/vectors/vault-app-approval-vectors-v1/`
at tag `vault-app-approval-vectors-v1.2` (tag object
`6e1dc2b5706c516b3e6075f6daa7bc601292bcac`, commit
`90e5c1d83a4773bed734a028f2a79bd6a50b9b64`). The sample version is
`vault-app-approval-vectors-v1`. v1.1 added four signed paired requests
(`app_secret_hour_approval`, `app_manifest_approval`,
`app_broker_action_approval`, `app_flow_secret_approval`); v1.2 adds three
key registrations after a key moves (`replacement_refused_while_stored_key_proven`,
`replace_app_keys_after_proof_moves`, `retry_app_keys_after_replacement`).
Every earlier case is byte-identical to the v1.1 pin.

`SHA256SUMS` is the producer's and checks `cases.json`; its SHA-256 digest is
`6772af1090a7d4dc8667feaea9c2b7795d48bffa827fd67fa1d957d8da524df3`. The
separate checksum for `README.md` in `crates/core/tests/pin_checksums.rs`
comes from the tag's export, not a producer manifest.

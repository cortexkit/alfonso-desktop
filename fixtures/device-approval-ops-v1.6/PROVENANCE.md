# Provenance

Copied byte for byte from `cortexkit/callosum`, `test-vectors/device-approval-ops-v1.6/`:

- Annotated tag: `device-approval-ops-v1.6`
- Tag object: `83f4a6af97d488f9b9c8dda56b9a2b181a4a0126`
- Commit: `7633fe72348f6151be479c1ab94a40daf26a31ba`

`README.md` and `SHA256SUMS` are the producer's, unchanged. The digest of
`SHA256SUMS` itself is
`c94eb393ac4f12c2c186e90374987e328f6b857e9f55f307b1bce5d6949d827c`.

Used by the tests of device approvals (`crates/wire/src/wire/device_approvals.rs`).
`operator_refusal` says why the person's confirmation is missing. The older
`device-approval-ops-v1` stays for cards from before their `revision`.

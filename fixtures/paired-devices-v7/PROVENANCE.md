# Provenance

Copied byte for byte from `cortexkit/callosum`, `test-vectors/paired-devices-v7/`:

- Annotated tag: `paired-devices-vectors-v7.0`
- Tag object: `4bf7dd6f897ffe646de00473f8d1a0b7a2294de3`
- Commit: `7633fe72348f6151be479c1ab94a40daf26a31ba`

`README.md` and `SHA256SUMS` are the producer's, unchanged. The digest of
`SHA256SUMS` itself is
`e14ec2649cdaf8c79e62aed56d4b31081f295ccd22a23fce6ac90c36a2b3a4bc`.

The list the vault and the message hub read; this app has no reader for it.
One test in `crates/wire/src/wire/computers.rs` holds the app's own device
list against it: the two name a device's kind in different members.

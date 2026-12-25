# Provenance

Copied byte for byte from Connected Devices (callosum)'s
`test-vectors/computer-pairing-ops-v12/` sample set, copied on
24 December 2026. The producer named no git tag or commit; its `README.md`
gives the callosum command that regenerates the samples. (Its relative link
to `../computer-pairing-ops-v11/README.md` is the producer's own text and
points outside this folder, which vendors only the v12 set.)

`README.md` and `SHA256SUMS` are the producer's, unchanged. Both listed files
matched `SHA256SUMS` before copying. The SHA-256 of `SHA256SUMS` itself is
`baf409fe3a036dec19c6a64c24a16656c2b0c85dfe629a5b07389ea11ba2741e`
(pinned in `crates/core/tests/pin_checksums.rs`).

Every case of `computer-pairing-ops-v11` is present here unchanged. The two
new cases at the end, `candidates_account_connected` and
`candidates_account_not_connected`, add `online` and, beside `online: false`,
`last_seen_ms` to `callosum.pairing_candidates_read` and `_watch` computers.
This set replaces `computer-pairing-ops-v11-pretag`, which was copied
before `computer-pairing-ops-v11` was tagged.

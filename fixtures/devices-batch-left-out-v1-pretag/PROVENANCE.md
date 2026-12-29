# Provenance

Copied byte for byte from Connected Devices (callosum)'s
`test-vectors/devices-batch-left-out-v1/` on 26 December 2026, before the producer tagged it.
Relative links in `README.md` are the producer's own text and point outside
this folder.

`README.md` and `SHA256SUMS` are the producer's, unchanged. Every listed file
matched `SHA256SUMS` before copying. The SHA-256 of `SHA256SUMS` itself is
`9fec2780e669446c08cc2359abe5df33491d01c23904ea9627c452290a38d7e6`
(pinned in `crates/core/tests/pin_checksums.rs`).

`cases.json` holds one reply in which a paired computer's row carries
`batch_left_out: "older_version"`.

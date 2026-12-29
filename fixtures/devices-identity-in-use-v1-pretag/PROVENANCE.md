# Provenance

Copied byte for byte from Connected Devices (callosum)'s
`test-vectors/devices-identity-in-use-v1/` on 26 December 2026, before the producer tagged it.
Relative links in `README.md` are the producer's own text and point outside
this folder.

`README.md` and `SHA256SUMS` are the producer's, unchanged. Every listed file
matched `SHA256SUMS` before copying. The SHA-256 of `SHA256SUMS` itself is
`121c35e1ac853ddd9139a051a50a6816eae423cae8673250b3311b673ba55507`
(pinned in `crates/core/tests/pin_checksums.rs`).

`cases.json` holds one reply whose `self` carries
`identity_in_use_elsewhere: true`.

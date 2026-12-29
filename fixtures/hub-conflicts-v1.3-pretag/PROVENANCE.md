# Provenance

Copied byte for byte from Connected Devices (callosum)'s
`test-vectors/hub-conflicts-v1.3/` on 26 December 2026, before the producer tagged it.
Relative links in `README.md` are the producer's own text and point outside
this folder.

`README.md` and `SHA256SUMS` are the producer's, unchanged. Every listed file
matched `SHA256SUMS` before copying. The SHA-256 of `SHA256SUMS` itself is
`6851f5c9941f2ab1c97375d68e55b91f3869f7706d1ad72761cea7361638e583`
(pinned in `crates/core/tests/pin_checksums.rs`).

`cases-v1.3.json` holds three replies in which this computer isn't paired with
the hub it knows, one for each value of the new member `unpaired_hub.reason`.
The earlier replies, without it, are in `../hub-conflicts-vectors-v1.2/`.

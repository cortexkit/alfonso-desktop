# Provenance

Copied byte for byte from Callosum's `test-vectors/device-access-v1.1/` at tag
`device-access-v1.1` (commit `271dd682cac4`). `shasum -a 256 -c SHA256SUMS` passes;
the sha256 of `SHA256SUMS` is
`ff3ace8cb78808d17f4b9942b58b7913ad571345532b41d7295a0eb335c6b4b1`.

This set adds `catalog-metadata.json`: the same device read from a daemon that
sends no operation titles, groups or requirements, and from one that does. The
v1 set in `../device-access-v1/` is unchanged at this tag.

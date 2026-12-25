# Sealed text fixtures

Copied byte for byte from Cingulate's `test-vectors/sealed-text-v1/` at tag
`sealed-text-v1`, commit `d7a1a0bbc2b190504e79672fad52c000dba1682a`
(Cingulate 0.23.0). All 41 entries in the producer's `SHA256SUMS` were verified
with `shasum -a 256 -c SHA256SUMS`. The checksum file itself is the 42nd file.
This provenance file is the only addition to the sample set.

The v1 generator used empty Hybrid Public Key Encryption (HPKE) info.
Production instead binds the card, field
and expected round through canonical JSON info under `ck-sealed-text/v1`; the
v1 sealed byte strings are not production-compatible. Tests compare the request
shape as parsed JSON, excluding the sealed bytes, and independently open a
deterministic seal with the required bound info. The corrected samples in
`../sealed-text-v1.1/` supply the expected byte-for-byte result.

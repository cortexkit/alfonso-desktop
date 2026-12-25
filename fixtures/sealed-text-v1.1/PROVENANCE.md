# Sealed text fixtures

Copied byte for byte from Cingulate's `test-vectors/sealed-text-v1.1/` at tag
`sealed-text-v1.1`, commit `68fb13917dda875f00cf9756b7191790c326608c`
(Cingulate 0.23.1). All 41 entries in the producer's `SHA256SUMS` were verified
with `shasum -a 256 -c SHA256SUMS`. The checksum file itself is the 42nd file.
This provenance file is the only addition to the sample set.

These corrected Hybrid Public Key Encryption (HPKE) samples bind the card,
field and round through canonical JSON info. Tests compare the encapsulated
key and ciphertext byte for byte, then compare the whole request as parsed
JSON after removing only the desktop's additional `clientFeatures` declaration
(`option-group`). They also open the producer's ciphertext with the README's
public, test-only private key and independently written info bytes.

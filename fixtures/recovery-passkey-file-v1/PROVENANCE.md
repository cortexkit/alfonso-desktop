# Recovery passkey file vectors

Copied byte for byte from the vault's (`claustrum`) tag
`recovery-passkey-vectors-v1` (tag object
`0c28c0c93babd22b360a5e50c212259ce3e77e8b`, commit
`cb05bd8b604ba2edcdf1fe5124d338458166c77d`), directory
`crates/credentials-core/tests/vectors/recovery-passkey-v1/`. Every file was
checked against the producer's `SHA256SUMS`; that file's SHA-256 digest is
`e524faf3c9fdca0f27c43dc390344d977c73b839e8538ebd8702a8a3bd16ee6f`. The
producer's files, its `README.md` included, are unchanged.

Run `sha256sum -c SHA256SUMS` from this directory to verify them.
`vectors.json` is the passkey file format's public test vector: the PRF input
and output, the credential id and the whole sealed file. The wire samples in
`../recovery-passkey-desktop-v1/` carry the same values, which the app's tests
check against each other.

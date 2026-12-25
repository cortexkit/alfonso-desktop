# Desktop recovery passkey samples

Copied byte for byte from the vault's (`claustrum`) tag
`recovery-passkey-vectors-v1` (tag object
`0c28c0c93babd22b360a5e50c212259ce3e77e8b`, commit
`cb05bd8b604ba2edcdf1fe5124d338458166c77d`), directory
`crates/credentials-module/tests/fixtures/recovery-passkey-v1/`. Every file
was checked against the producer's `SHA256SUMS`; that file's SHA-256 digest is
`a7ceb2dcaaee86b03b674ebbeed2246f687d1a018fdae19a3f2c6aca2c8623e0`. The
producer's files, its `README.md` included, are unchanged.

Run `sha256sum -c SHA256SUMS` from this directory to verify them. The samples
record `recovery.passkey_prepare` and `recovery.passkey_seal`: each request,
the successful replies and every refusal. The vault keeps the public
recovery-key-v1 test key, so the PRF input, PRF output and sealed file are
the public vector's in `../recovery-passkey-file-v1/`, never real key
material.

The producer's directory also holds `cli-transcripts.json`, the command
line's output for `ck auth recover` and `ck auth recovery-key import`. It is
not a reply this app reads and its `SHA256SUMS` doesn't list it, so it is not
copied here.

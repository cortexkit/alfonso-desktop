# Desktop recovery file choice samples

Copied byte for byte from the vault's (`claustrum`) tag
`recovery-file-choice-v1.2` (CortexKit/claustrum, commit
`ab0dfcfa623f9bf5340d06bd726867a87c840f41`), folder
`crates/credentials-module/tests/fixtures/recovery-file-choice-v1/`. Every file
was checked against the producer's `SHA256SUMS`; that file's SHA-256 digest is
`892d6eef08b3809156101da5f5783bb67570c5604ead38fde94313cb5d125790`. The
producer's files, its `README.md` included, are unchanged.

Run `sha256sum -c SHA256SUMS` from this directory to verify them. The samples
record creation with a passkey or password file, making files for an existing
key, and file creation refusals.

v1.2 changes only the words of the confirmations: they name the recovery key,
not a vault.

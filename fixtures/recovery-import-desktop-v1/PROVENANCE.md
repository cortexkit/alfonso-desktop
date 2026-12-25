# Desktop recovery-key import samples

Copied byte for byte from the vault's (`claustrum`) tag
`recovery-import-desktop-v1.1` (CortexKit/claustrum, commit
`3c944e064bf5285a2445f8964fa3f62892bf13e3`), folder
`crates/credentials-module/tests/fixtures/recovery-import-desktop-v1/`. Every
file was checked against the producer's `SHA256SUMS`; that file's SHA-256
digest is
`e6fbce5142a45a1ff406fd947658b2a7d5a80f564723eac9f63238d6b92f4318`. The
producer's files, its `README.md` included, are unchanged, so the README's
links into the vault's own tree do not resolve here.

Run `sha256sum -c SHA256SUMS` (or `shasum -a 256 -c SHA256SUMS`) from this
directory to verify them. The samples record `recovery.key_import`, which
takes the recovery key the person's other computers keep onto this computer:
21 request and reply pairs, for the three sources (the 24 words, a password
file and its password, a passkey file and its passkey's PRF output), a key
already kept, and every refusal the vault gives. The contract is section 19e
of the vault's `docs/wire-contract-v1.md` at the same commit.

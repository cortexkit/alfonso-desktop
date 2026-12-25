# Desktop recovery-key creation samples

Copied byte for byte from the vault's (`claustrum`) tag
`recovery-create-desktop-vectors-v1` (tag object
`eb2f29ea58b10ad06e3dc0079ffb75b4a323f0b6`, commit
`39d8de2de4fb8b386fd20c65173c988b45a6566d`). Every file was checked against
the producer's `SHA256SUMS`; that file's SHA-256 digest is
`9957aa3ead6f6f7db44b0fdf4531108c28dc4884d744dda203dc2f362b7fb16c`. The
producer's files, its `README.md` included, are unchanged.

Run `sha256sum -c SHA256SUMS` from this directory to verify them. The samples
record `recovery.key_create_prepare` and `recovery.key_create_confirm`: each
request, the successful replies and every refusal. The words in
`prepare.success.json` are the placeholder `<recovery-words>`, never a real
key's words.

The newer set in `../recovery-status-desktop-v1/` supersedes two of these
files: `prepare.recovery_key_unreadable.json` and
`confirm.recovery_key_unreadable.json`. A vault from that tag on replaces an
unreadable key instead. They stay here as the wire's history, and the app
still reads them as refusals from an older vault.

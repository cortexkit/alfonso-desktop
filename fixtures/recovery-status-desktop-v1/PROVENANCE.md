# Desktop recovery-key status and repair samples

Copied byte for byte from the vault's (`claustrum`) tag
`recovery-status-desktop-vectors-v1.4` (CortexKit/claustrum, commit
`ab0dfcfa623f9bf5340d06bd726867a87c840f41`), folder
`crates/credentials-module/tests/fixtures/recovery-status-desktop-v1/`. Every file was checked against
the producer's `SHA256SUMS`; that file's SHA-256 digest is
`cd0c4f3edf1a286ea0022284052f9dc67c92dfae84955b802478a59a27979003`. The
producer's files, its `README.md` included, are unchanged.

Run `sha256sum -c SHA256SUMS` from this directory to verify them. The samples
record `recovery.status` in each state the vault reports (no key, kept, a
change not finished, an unreadable key, a conflict between computers),
`recovery.key_change_discard` with its refusals, and a replacement of an
unreadable key: the computer check the vault asks for, then prepare and
confirm.

`unreadable-replace.prepare.json` and
`unreadable-replace.recovery_key_changed.json` supersede
`prepare.recovery_key_unreadable.json` and
`confirm.recovery_key_unreadable.json` in `../recovery-create-desktop-v1/`.

v1.2 adds `passkey_file_made_at_ms` (a number or null) and
`passkey_file_older_key` (a boolean) to every status-shaped reply, and two
samples: `status.passkey-file-made.json` (newest file made at
1800000000002 for the kept key) and `status.passkey-file-older-key.json`
(no file for the kept key, files open an older key only). Eight older
replies changed bytes only to carry the new members (`null` and `false`).

v1.3 also carries `password_file_made_at_ms` in status-shaped replies.

v1.4 changes only the words of the confirmation in
`unreadable-replace.prompt.json`.

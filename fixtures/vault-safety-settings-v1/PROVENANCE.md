# Vault safety settings samples

Copied byte for byte from the `claustrum` repository's
`vault-safety-settings-vectors-v1.1` tag, at claustrum master commit
`3933b059`, under
`crates/credentials-module/tests/fixtures/vault-safety-settings-v1/`.
Every file was checked against the producer's `SHA256SUMS`; that file's
SHA-256 digest is `0b13ceba52ef183394dca4dbb1c1abf5272299a33f72b32bccac3868ae28092e`,
which the desktop's `pin_checksums` test pins. The producer's files are
unchanged. The producer's `SHA256SUMS` covers only
`vault-safety-settings.json`; `README.md` is the same bytes as at the
earlier `vault-safety-settings-vectors-v1` tag
(`81fc90fa5eddc8814f1a918612541569ea349413`).

Against that earlier tag, v1.1 changes only the two recorded
`login.providers` catalogs: each drops `apikey:ai21` and adds 60 rows (the
browser sign-ins `antigravity:google`, `oauth:google`,
`oauth:google-workspace`, `oauth:slack` and `oauth:mcp`, and 55 key
providers), growing from 321 to 380 rows. At `"ask"`, 49 of the new key
rows carry `media_choice: true`, 77 rows in all. The Google Workspace and
Slack rows here carry no `client` field.

Run `sha256sum -c SHA256SUMS` from this directory to verify the producer's
checksums. The samples record `login.providers` with the vault's
`media_keys_for_new_keys` setting at `"automatic"` and at `"ask"`, where key
rows whose provider would also serve voice and media carry
`media_choice: true`; a key session's `login.start`, `login.watch` and
`login.complete` with `media: true` and `media: false`; and `apikey.create`
with each answer. Claustrum's `docs/wire-contract-v1.md` at that commit
describes the fields (`media_choice`, `media`, `media_dropped`).

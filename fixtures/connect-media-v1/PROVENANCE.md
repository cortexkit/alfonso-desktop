# Connect card media choice samples

Copied byte for byte from the `claustrum` repository at
`cb05bd8b604ba2edcdf1fe5124d338458166c77d` (annotated tag
`connect-media-vectors-v1`, tag object
`716151c108b8cae9aa1819a161c5f22a3862d0a3`, claustrum master), under
`crates/credentials-module/tests/fixtures/connect-media-v1/`.
Every file was checked against the producer's `SHA256SUMS`; that file's
SHA-256 digest is `c7277c685e950e6c51e8617e2b6788a424624234b5cd2980b931740865108d76`.
The producer's files are unchanged.

Run `sha256sum -c SHA256SUMS` from this directory to verify the producer's
checksums. The samples record, with the vault's `media_keys_for_new_keys`
setting at `"ask"`, a key session opened from a connection card
(`login.start` with a `connect_ref`, then `login.watch` and `login.complete`)
with `media: true` and with `media: false`, where the watch's `done` event
reports `media_dropped` in `notes` for `media: false`; `key.create` for an
App Store Connect token key from a connection card with `media: false`; and
the `invalid_params` refusal of `login.start` with `media: null`.

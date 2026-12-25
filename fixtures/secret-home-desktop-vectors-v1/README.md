# Vault home vectors for the desktop route

The six `home.*.json` files are copied byte for byte from
[Claustrum](https://github.com/cortexkit/claustrum),
`crates/credentials-module/tests/vectors/secret-home-desktop-v1/` at tag
`secret-home-desktop-vectors-v1` (commit `8da02f12666993596096527709a559dab9d479df`).
`SHA256SUMS` lists their digests.

Each file holds one `secret.home` call made by a trusted desktop app: the request,
the reply bytes as `reply_b64url`, their `reply_sha256`, and `reply_frame_type`
(`response`, or `error` for a call the vault refused before reading it). The role
answers match the phone's samples in `secret-home-vectors-v1`. An app the daemon
did not stamp gets the uniform `not_found` refusal, which never proves a home.

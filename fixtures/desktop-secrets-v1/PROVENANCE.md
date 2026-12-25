# Provenance

The vault's agent-secrets samples for the trusted desktop route, copied byte
for byte from `crates/credentials-module/tests/vectors/desktop-secrets-v1/`
in claustrum at the tag `desktop-secrets-v1.2`.

- Claustrum commit: `ae404af3c6ed` (v1.2); `SHA256SUMS` sha256
  `56d33779653f26bd35cc8f91e6bb0d42a7294aba90b679edc8832f019119eb1c`.
- v1.2 adds five puts: a site login with and without its one-time-code link,
  a sudo password, and two sudo refusals (an empty target user, and local
  programs turned off on that vault). The thirteen v1.1 JSON files are
  byte for byte unchanged; v1.1 had added the README and `SHA256SUMS` to
  v1's files.

Each file holds the request, the reply bytes as `reply_b64url` and their
`reply_sha256`. Put and revoke go through `operator.op` (`admin.secret_put`,
`admin.secret_revoke_grant`).

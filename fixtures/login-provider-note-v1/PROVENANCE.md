# Provenance

The Credential Vault's (`cortexkit/claustrum`) `login.providers` samples from
its tag `login-provider-note-v1` (commit
`b75087bbef89efecc6380264ea5169db1435089c`), taken before the tag and
unchanged in it.

`README.md`, `login-providers.json` and `SHA256SUMS` are copied byte for byte
from the hand-over's `login-provider-note-v1/` folder.
`shasum -a 256 -c SHA256SUMS` passes (the manifest covers `README.md` too), and
`SHA256SUMS`'s own SHA-256, pinned in `crates/core/tests/pin_checksums.rs`, is:

    9923f7b33f00545101af41ad5f1263b9fd8f2b7bca1719499e8795df12c513a5

On both the desktop and the phone route, the `apikey:google` key row carries
`note` beside `key_url`: the sentence a person reads before entering that key.
Every other row has no `note`, and `note` is never null or empty. Earlier
`login-providers` fixture sets stay as they were, without `note`.

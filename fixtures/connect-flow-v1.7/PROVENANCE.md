# Provenance

The Credential Vault's (`cortexkit/claustrum`) `connect.describe` samples from
its tag `connect-flow-v1.7` (commit
`b75087bbef89efecc6380264ea5169db1435089c`), taken before the tag and
unchanged in it.

`README.md`, `connect-describe.json` and `SHA256SUMS` are copied byte for byte
from the hand-over's `connect-flow-v1.7/` folder.
`shasum -a 256 -c SHA256SUMS` passes (the manifest covers `README.md` too), and
`SHA256SUMS`'s own SHA-256, pinned in `crates/core/tests/pin_checksums.rs`, is:

    e98b49ddec4b2489d1fee8c5a8492facba530861fa7b2d588197305aca35c251

On both the desktop and the phone route, `google`'s key row carries `note`
beside `key_url`: the sentence a person reads before entering that key. Every
other row has no `note`, and `note` is never null or empty. Earlier
`connect-flow` fixture sets stay as they were, without `note`.

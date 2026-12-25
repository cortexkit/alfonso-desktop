# Provenance

The Credential Vault's (`cortexkit/claustrum`) `connect.describe` samples from
tag `connect-flow-v1.6`, at commit `03357f866aa5feedac4dc57eabcbe4ba432ab5e8`
(public repository `cortexkit/claustrum`).

`README.md`, `connect-describe.json` and `SHA256SUMS` are copied byte for byte
from `crates/credentials-module/tests/fixtures/connect-flow-v1.6/` at that tag.
`shasum -a 256 -c SHA256SUMS` passes, and `SHA256SUMS`'s own SHA-256, pinned in
`crates/core/tests/pin_checksums.rs`, is:

    2f9cf8717dfc4e89788f490e07a75bccb6a584d35bef03734a12b50256f6c992

`connect.describe` gives `key_url` on the single-field keys (`github`, `openai`)
and omits it on the several-field key (`appstoreconnect`) and on the browser
sign-in (`google-workspace`), on both the desktop and the phone route. Earlier
`connect-flow` fixture sets stay as they were, without `key_url`.

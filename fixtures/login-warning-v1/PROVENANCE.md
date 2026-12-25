# Provenance

The Credential Vault's (`cortexkit/claustrum`) `login.providers` samples from
tag `login-warning-v1`, at commit `03357f866aa5feedac4dc57eabcbe4ba432ab5e8`
(public repository `cortexkit/claustrum`).

`README.md`, `login-providers.json` and `SHA256SUMS` are copied byte for byte
from `crates/credentials-module/tests/fixtures/login-warning-v1/` at that tag.
`shasum -a 256 -c SHA256SUMS` passes, and `SHA256SUMS`'s own SHA-256, pinned in
`crates/core/tests/pin_checksums.rs`, is:

    4929a8d06541056d6e4bf9473617c26fb3172b06a4f656ad09ee07af7f9f9e88

This tagged set replaces the pre-tag copy that stood here as
`login-warning-v1-pretag`. Compared with that copy it adds `oauth:google`
(382 entries, still the same two warnings) and narrows `key_url` to the 269 key
entries whose `https` page where a person makes the key the vault knows: entries
where the vault knows only documentation or an unrecognisable host (94 key
entries, App Store Connect among them) have no `key_url`.

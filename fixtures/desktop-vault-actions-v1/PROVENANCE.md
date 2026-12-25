# Desktop vault action replies

Copied byte for byte from the `claustrum` repository at the tag
`desktop-vault-actions-samples-v1.2` (commit
`f4313a9f54edc8e77447132689c0a5dc29d147b0`), under
`crates/credentials-module/tests/fixtures/desktop-vault-actions-v1/`. v1.2 adds
`desktop-key-create.json`: `gateway.create` and `apikey.create` (the Sign-ins &
keys forms for a company gateway and for a key under a name), with their
refusals and the `connectors.list` row a created key gets.

The upstream `SHA256SUMS` has SHA-256 digest
`5ee27065c3a2782d1a222a97cc501a917993c64cc3b95e03b5c9da77defb9ef4`.
Run `sha256sum -c SHA256SUMS` from this directory to verify the producer's
checksums. These are reply and stream samples, not request recordings.

# Source

Repository: cortexkit/claustrum (Credential Vault), `crates/credentials-core/tests/vectors/secret-flow-credential-v1.json`.

- Tag: `connect-flow-v1` at commit `bb3bccee96cd60a5891676939f7c89bb9bd92054`
- sha256 of `SHA256SUMS`: `4b75ab3abb2bad5f16e47eaf5a14f444215e3f5dbd3f1a1dd6efc7a34ac13f57`

Every file except this note is copied byte for byte from that tag and checked
against the `SHA256SUMS` beside it.

The file holds the vault's canonical signed bytes (`statement_jcs_hex`) and
their sha256 for the two flow statements a vault request can carry besides
`ck-secret-flow-statement/v1`: `ck-secret-flow-credential-statement/v1`, which
names one stored entry, and `ck-secret-flow-connect-statement/v1`, which names
a provider and the `connect_ref` that ties a sign-in or key made from an
approval card to that card's request instead.

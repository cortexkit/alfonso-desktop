# Provenance

Copied byte for byte from Cingulate's `test-vectors/desktop-vault-cards-v1/`
at tag `desktop-vault-cards-v1.2` (commit
`3d8b7e7ca183f50def93f4e4d8f6aa1db2d3c4c8`). `SHA256SUMS` is the producer's
and its SHA-256 is
`502e2a9d859d8933ccb79c09a1ee3f469ad45cef756562f9fcc96a5b0a993c98`.

It was first copied at commit `a4f3470784889cee597ad9965cf6dbf598afa48b`
under this folder's name. Despite the `fed` label, the producer's README
describes an unscoped, non-federated route. The samples do not establish that
a desktop receives these cards from another computer it is paired with.

The two recorded `list_pending` requests still name
`manifest-binding-approval` in `clientFeatures`, as installed apps did; no
test compares them with the features this app declares now.

# Cingulate's standing-denial vector

Copied unchanged from cingulate's `test-vectors/permissions-v1/` at tag
`permissions-federated-deny-v1` (tag object
`6533dce063471b12e3eac616fd208d3025da3c31`, commit
`169d6dc982745e9b07b6a7a5e6c1221c11c4af8f`). It matches the `SHA256SUMS`
beside it in that tree:

    af4e527099ded2ef0fed1d8a5b50ecb5154b6d79138320230320d0e53b82270b  provider-list-federated-deny.json

It is a provider's `permissions.list` reply, which Cingulate relays
unchanged inside `permissions.list_all`: one grant to everything on a paired
computer and one standing denial (`effect: "deny"`) of the same subject to
one program on it. The tests wrap its grants in a `list_all` reply.

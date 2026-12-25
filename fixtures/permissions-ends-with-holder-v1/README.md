# Cingulate's grant-lifetime vector

Copied unchanged from cingulate's `test-vectors/permissions-v1/` at tag
`permissions-ends-with-holder-v1` (commit
`56fa35f2d8f10f6ce3a7bca446d0fab635e15c53`). It matches the `SHA256SUMS`
beside it in that tree, whose own sha256 is
`edad8c82efe5a6a413b1a5997f37600fb81f531626b7a7ec43d9cd4140288107`:

    1cbd85f525dd667cc3b00c36a908db386e99c0c6a40591d492f27cadeb3dacbc  provider-list-ends-with-holder.json

A module's own `permissions.list` reply, which Cingulate relays unchanged in
its list: two grants held by a worker that also end as soon as that worker
ends (`ends_with_holder: true`), one with an expiry and one without, and one
held by an agent that lasts until it is revoked.

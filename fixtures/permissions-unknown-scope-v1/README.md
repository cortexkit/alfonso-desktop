# Cingulate's unknown-scope vector

Copied unchanged from cingulate's `test-vectors/permissions-v1/` at tag
`permissions-unknown-scope-v1` (tag object
`7355ea4a246a172751998013c52e1b28fd676e5c`, commit
`b1104f2cafdfdc63a141c1db3fd1f00198d25659`). It matches the `SHA256SUMS`
beside it in that tree:

    4a519075c3e3e30b1d1715770720beece78b883369da5af422b357e363862f3a  provider-list-unknown-scope.json

It is a provider's `permissions.list` reply with two claustrum rows whose
`scope` tokens (`local_sudo`, `local_ssh_sign`) no reader knows yet: one held
by an agent and expiring, one held by a worker. permissions/v1 says `scope`
is opaque to readers, so each row is kept, shown with its `scope_label`, and
revocable. The tests wrap its grants in a `list_all` reply.

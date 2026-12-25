# Cingulate's holder-label vector

Copied unchanged from cingulate's `test-vectors/permissions-v1/` at tag
`permissions-holder-labels-v1` (commit `192a1a31c7205a268145e73e38b6473dc6d8a4c1`). It
matches the `SHA256SUMS` beside it in that tree:

    d046ea5cca0684441ab2a0f7f38a1e059cab0c757c0f4ee6d047172380ef0c8f  list-all-holder-labels.json

It holds a request and its reply without the `{"result": ...}` around it on
the wire. `permissions.list_all` with three grants: one held by a module that
the permissions module named from that module's own declared display name,
one held by an enrolled device with the name the person approved, and one
held by a module that declared no name, which carries no label. The tree's
`.jcs` copy of the same vector is not used.

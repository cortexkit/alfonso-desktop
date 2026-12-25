# Catalog install reviews

Copied byte for byte from `test-vectors/catalog-install-review-v1/` in
`github.com/cortexkit/entorhinal` at `catalog-install-review-v1.4` (tag object
`6665c75dd7101d3e038b887c2dba16c37b675784`, commit
`8281408122ceb0c1b96edad855bcc14b7e97999f`).
`SHA256SUMS` has SHA-256 `93d78922109cc54e4c71e44a49153ea008238147a89ba41f589b0eacb9cba10e`.
The standalone flow reviews use the answers pinned separately in
`fixtures/catalog-flow-view-v1/`. The request for the memory review flow
omits the version to exercise a change between initial review and approval.
The desktop itself sends the version the person picked.

The persona recordings with installed flows use a stand-in for Automations.
The separate `catalog-flow-view-v1.1` samples show its real replies.

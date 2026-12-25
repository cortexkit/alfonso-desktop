# Core's artifact list vectors

Copied unchanged from prefrontal's `test-vectors/artifact-list-operator-v1/` at tag
`artifact-list-operator-vectors-v1` (commit `6eed5b2db4404b5c30cb70f573c0a58309d2b291`). They match the
`SHA256SUMS` beside them in that tree:

    3eab6bcd3eabf357b02a3ead9883b5ba7f3dffc2f33e909a23860d3cdf775b1f  operator-page-2.json
    dcb36513abdb310e8025f005c1a462448b9397261ef2e1022302bc057f7e6936  operator-page.json

Each holds an `artifact.list` request for one Alfonso's artifacts by its
`agent_id`, as core serves an operator, and core's reply as the wire body's
text, `{"result": ...}` included: a first page, with its `next_cursor`, and
the last. The tree holds more vectors, which this app's tests do not use.

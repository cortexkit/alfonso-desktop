# insula's quota wire vectors

Copied unchanged from insula's `test-vectors/quota-wire-v1/` at tag
`quota-phone-v2.1` (commit `8663449384b91ce789693fb989ae06693a4565d2`). They
match the `SHA256SUMS` beside them in that tree:

    6ec7256b94e7ddb4bfff0a49eb5e73e191503454bfbb56f9046782bc705e6065  usage-get.json
    e51b4a1e09f833d809596adbbd794c4ff7ffca20d5d4925e7f39e4042158dad3  usage-watch-read-now.json
    d314cb619f9cd7fd441b28807b5b205612292e4a9e36ff3925b5779c581ecd1b  usage-watch-row-change.json

`usage-get.json` is the exact body insula's `usage.get` handler sends, from
stub providers through its real registry: fresh, exhausted and stale readings,
credit pools of each funding, saved resets, an account insula cannot read, and
named extra windows. The two watch files are the first two notices of a
`usage.watch`: one that says to read now, and one that names the account that
changed. Notices carry no quota data.

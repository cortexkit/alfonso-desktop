# A yes to a saved login that also covers signing in

Copied byte for byte from `cortexkit/cingulate`, tag `secret-sign-in-v1`,
`test-vectors/secret-sign-in-v1`. The names, ids and keys are invented.

`permission-card.json` is a Fonso's own request and `worker-card.json` a worker's, each as
this computer and as a paired one lists it, with every answer. `refusals.json` has the
filings that Approvals doesn't take.

`SHA256SUMS` covers the README and every recording. `crates/core/tests/pin_checksums.rs` pins
its own digest before it checks each file against that list.

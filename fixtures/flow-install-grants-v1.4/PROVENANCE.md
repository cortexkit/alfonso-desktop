Copied byte for byte from Cingulate at tag `flow-install-grants-v1.4`
(tag object `6db74c24`, commit `f3042e88`). The producer’s
`SHA256SUMS` covers the README and every JSON recording. The test in
`crates/core/tests/pin_checksums.rs` pins the manifest.

Against v1.3 only `vault-mixed-flow-and-connection-batch.json` changed:
its prompt names the flow and it carries the "Reaches the web" and
"Uses secrets" rows. The grant and statement bytes are unchanged.

Copied byte for byte from Cingulate’s recordings under the tag `flow-install-grants-v2.3`
(cortexkit/cingulate, commit `ca5c0a77`), folder `test-vectors/flow-install-grants-v2`. They come from the
real handler. Against `flow-install-grants-v2.2` only `both-forms.json` differs: an answer that signs two or more
things takes one signature over all of them, and the older form, a signature for each, is refused
while the card stays open. The producer’s `SHA256SUMS` (SHA-256
`28deec6eaa86fa2fd365da5dc1cced9257a6de1aa6a3a6bb7c150c2d0853e6a8`) covers the README and every JSON recording. The desktop
check pins the manifest.

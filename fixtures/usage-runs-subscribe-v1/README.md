# Runs change watch samples

Copied byte for byte from Astrocyte's `usage-runs-subscribe-v1` tag at commit
`eb79a73168a7a0ba38e3b487158c3b0a2bf285f0`.

`SHA256SUMS` checks the request, notice and refusal samples. Its own SHA-256 is
`1a7c566322edb42464d0ce87a34d13be2e046fc427d031edbf23d825cb201baf`.
`ASTROCYTE-README.md` is the producer's original README.

The request opens `usage.runs.subscribe` with empty params. Notices are bare
objects, not wrapped in `result`; each one asks the client to re-read Runs.

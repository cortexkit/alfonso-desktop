# Bot permission cards and their inventory rows

Copied byte for byte from `test-vectors/bot-grants-served-v1/` at
`cortexkit/cingulate` tag `bot-grants-served-v1.1`, commit
`cfd7a3f6d35e4e97f6e309a4123cab350455ec49`. The producer's `SHA256SUMS`
covers the README and every recording. Only this note is local.

The operator card replies already include their `result` envelope. Each
permission listing records the handler's success body under `reply`, before
the transport wraps it in `result`.

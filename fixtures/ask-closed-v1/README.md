# Prefrontal's closed-ask reads

Copied byte for byte from prefrontal's `test-vectors/ask-closed-v1/` at tag
`ask-closed-v1` (tag object `5ba6c558004908d65ee4b353fc5b63b8b463fbc4`,
commit `ec0ca6d667d41e7e50bf79eea4e8a1eb261f2a49`). Every sample was checked
against the producer's `SHA256SUMS` before copying. That file's SHA-256 digest
is `a2587c5b6631f26a3136192552f66eaf3c58f85408b1b2aa8c0f1b29e03aec62`.

`SHA256SUMS` is copied unchanged and covers the eight JSON files. The
producer's README is kept as `CORE-README.md`; it says which `ask.get`
fields record each way an ask can close, and how long prefrontal keeps them.
The tests decode the samples as served, inside their `result` success
wrappers.

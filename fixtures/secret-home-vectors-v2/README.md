# Vault home vectors

`secret-home-v2.json` is copied byte for byte from the recording supplied by
[Claustrum](https://github.com/cortexkit/claustrum),
`crates/credentials-module/tests/vectors/secret-home-v2.json` at tag
`secret-home-vectors-v2` (commit `6aa97297616b`). The supplied `SHA256SUMS`
lists the file's SHA-256 digest:
`e6856f7a60a10b33ec829abe6cad8b98bcc4ca1cfaa165b41503585d4841b188`.

The desktop tests replay the recorded `secret.home` bytes, including a refusal
inside a result envelope and a bare error frame. The list refusal in the same
file is not a `secret.home` reply.

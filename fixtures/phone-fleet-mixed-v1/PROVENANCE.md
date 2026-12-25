# Provenance

`README.md`, `SHA256SUMS`, and `cases.json` are byte-for-byte copies of the
recording supplied by [Claustrum](https://github.com/cortexkit/claustrum) from
`crates/credentials-module/tests/fixtures/phone-fleet-mixed-v1/` at tag
`phone-fleet-mixed-v1` (commit `5728ef5c392d`).

The SHA-256 digest of `SHA256SUMS` is
`4e4dbd2c412342ad92afe88d222753994d40d8315b9e2183962bbda43bc021c7`.
The producer's `README.md`, which is not listed in that manifest, has digest
`b86f9ccec93143ce2d0a4441f0c0ac438964b95abf27b7540a702e01edd9c318`.

The desktop tests replay only the recorded `secret.home` replies. They check
what these inputs tell the current reader about where the vault is. The phone
replies omit `desktop_approval`; they do not prove desktop approval authority.

# Provenance

Copied byte for byte from Callosum's `test-vectors/remote-pairing-ops-v2/` at tag
`remote-pairing-ops-vectors-v2.0` (tag object `c9eacae67a3bb5c9fa3ec0f2ae1727d4c4415774`,
commit `b48ed07aa3599a910561c306ee49ae2f159cde70`). Both listed files were checked
against the producer's `SHA256SUMS` before copying; that file's SHA-256 digest
is `699579c2a40423c1794170d597a31d1840c64b6e225e09dfe9cd7ab2be5bbbf6`.
`README.md` and `SHA256SUMS` are the producer's, unchanged.

Compared with `remote-pairing-ops-v1` (tag `remote-pairing-ops-vectors-v1.1`), only
`vault-hold-dispatch-refused` differs: the refusal now carries `detail.reason`
`"vault_hold"`. `remote-pairing-ops-v1` stays for tests of an older computer that
sends `fed_not_exposed` with no `detail`.

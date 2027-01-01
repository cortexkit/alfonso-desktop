# Recovery lock v1

`samples.json`, `README.md` and `SHA256SUMS` are copied byte for byte from
`shared-ckcred-readers/recovery-lock-v1/samples/` in `cortexkit/claustrum`, tag
`recovery-lock-v1` (Credential Vault 0.14.0, commit `69967f02`). The sample
bytes were verified against the producer's `SHA256SUMS`.

The recorded confirmation comes from `ck auth recovery-key cover`. Its reply
and status are used here; the desktop request follows the separate
`recovery.lock_confirm` contract and carries neither `op` nor `v`.

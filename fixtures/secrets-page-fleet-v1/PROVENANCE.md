# Provenance

From Claustrum's Secrets page samples, copied byte for byte before their tag, in
`secrets-page-fleet-v1.2-pretag` (no tag or commit yet). `shasum -a 256 -c SHA256SUMS`
passed before the copy. The manifest has SHA-256
`9a7cefee57c6d2ed7026ed71f051e3b0dba023da361e24169cfc6368a203d2f0` and covers
only `cases.json`; `crates/core/tests/pin_checksums.rs` also pins the README,
whose SHA-256 is `dc1a34bd5542723692cbb3e58d17ca863e7c92f268ef964de96845779f165816`.

This set changes `copy_removal_pending` only, in both the `desktop` and `phone`
replies: a copy whose removal has started carries `removing: true` beside the
`state` its computer still reports, and once `state` is `removed` the member is
gone.

Earlier pins in this folder were tag `secrets-page-fleet-v1` (commit `6bbe77ae`)
and tag `secrets-page-fleet-v1.1` (commit `b81d0ee5`) on Claustrum master.

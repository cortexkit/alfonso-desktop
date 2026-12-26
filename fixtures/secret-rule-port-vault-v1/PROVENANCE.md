# Provenance

- Repository: `cortexkit/claustrum`
- Tag: `secret-rule-port-vault-v1` (commit `a32b9b83c805e680e5b9556222e58fdf739724dc`)
- For: saved keys for a port or an IP address, from the vault's own handlers with invented
names, addresses and keys. The app reads `list.json` and `put.json`, and the refusal in
`put.json`; `deposit.json` and `use.json` are a phone's, and here only their rules and
refusals are read. Nothing here reads `flow.json`, `targets.json` and `sync-features.json`.

Every file but this one is the producer's, byte for byte. `SHA256SUMS` is the producer's
manifest, and `crates/core/tests/pin_checksums.rs` pins it.

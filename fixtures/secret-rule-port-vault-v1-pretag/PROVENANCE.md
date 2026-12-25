Copied byte for byte from Claustrum’s recordings of saved keys for a port or an IP
address (`secret-rule-port/v1`), before that tag was made. They come from the vault’s
own handlers with invented names, addresses and keys. The copy has no `SHA256SUMS`, so the desktop check pins the README and each
recording to its own digest. The README also names `flow.json`, `targets.json` and
`sync-features.json`, which aren’t kept here. The app reads `list.json` and
`put.json`, and the refusal in `put.json`; `deposit.json` and `use.json` are a phone’s,
and here only their rules and refusals are read. Replace this folder with the tagged one
once the tag exists.

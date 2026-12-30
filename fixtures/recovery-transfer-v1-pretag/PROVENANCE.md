# Recovery key transfer recordings (before tag)

Copied byte for byte from the vault producer’s `recovery-transfer-v1-pretag`
handoff. The three desktop operations and their reply shapes are specified in
`claustrum`’s `docs/wire-contract-v1.md` §19i at commit
`fca9d04d08e5b4579448d6cfd59593f74a1f2ff8` on the vault’s `next-vault-1229` branch.
The producer hadn’t tagged the recordings when it handed them over.

The producer’s `SHA256SUMS` is pinned at
`bf82ca09015e0d40353861406b8978a8fecc7c0789042094beeb519fb59682ee`.
The desktop wire tests replay the 46 whole responses in `desktop-replies.json`;
the other files are included unchanged to preserve the producer’s set.

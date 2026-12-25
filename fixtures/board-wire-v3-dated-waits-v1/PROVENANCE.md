# Provenance

From Prefrontal's `test-vectors/board-wire-v3-dated-waits-v1/` at tag
`board-wire-v3-dated-waits-v1.1` (commit `1fcefc8938d4b259cb549c85b6d6cc25385c8771`).

`board-wire-v3-timer-waits.json` is the producer's file byte for byte, and matches
the producer's `SHA256SUMS`.

This copy of `board-wire-v3-own-item-chain.json` differs from the producer's in
one agent's name: the agent name `AGAUTH` is replaced by `Clio` in all eight places
where it appears (the waits' `display_name` and `on`, and `Get AGAUTH sign-off`
which becomes `Get Clio sign-off`). The producer's file had SHA-256
`489d8c1c1098bac24e16ccf547c5715b71a5053d483fd1e8148a7fab6f837ba7`; this copy has SHA-256 `3c96e773ba992dcda9d65e70fd8443a7789b34d18a62ac1c5e8f580a16bf0428`. There is no
producer checksum manifest in this folder.

    3c96e773ba992dcda9d65e70fd8443a7789b34d18a62ac1c5e8f580a16bf0428  board-wire-v3-own-item-chain.json
    1a37e0435f7bfb34ef1d93d45d798a79448372526a6680042ee0d7d5c9c10c9e  board-wire-v3-timer-waits.json

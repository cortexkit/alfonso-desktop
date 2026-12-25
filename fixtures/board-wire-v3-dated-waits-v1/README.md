# Core's dated-wait board samples

Copied from prefrontal's `test-vectors/board-wire-v3-dated-waits-v1/`
at tag `board-wire-v3-dated-waits-v1.1` (tag object
`ab6330325a1ca06384f2f195d5bbad21dbfdfd16`, commit
`1fcefc8938d4b259cb549c85b6d6cc25385c8771`). The timer-waits file matches
the producer's `SHA256SUMS`; the own-item-chain file differs from the
producer's by one agent's name (see `PROVENANCE.md`). Their SHA-256 here:

    3c96e773ba992dcda9d65e70fd8443a7789b34d18a62ac1c5e8f580a16bf0428  board-wire-v3-own-item-chain.json
    1a37e0435f7bfb34ef1d93d45d798a79448372526a6680042ee0d7d5c9c10c9e  board-wire-v3-timer-waits.json

Each is a bare `board.state` board recorded by core's own handler.
`board-wire-v3-timer-waits` has a lane whose open items all wait on timers more
than a day after its `changed_at_ms` (it folds into the board's Later group), a
lane with a nearer timer and a date the agent set (it doesn't), and a done item.
Timer items carry `eta_source: "wait"` and `eta_ms` at the timer's fire time.
`board-wire-v3-own-item-chain` has a wait on the owner's own item, with an
optional `wait.via` this app doesn't read.

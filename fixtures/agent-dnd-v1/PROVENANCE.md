# Desktop fixture pin

The producer's README.md and samples are from Prefrontal's
`test-vectors/agent-dnd-v1/` at tag `agent-dnd-v1.5`, commit
`a1bce574356ccc1f3f4e1708be38a43142536784`.

SHA-256 of the producer's `SHA256SUMS`:
`71320331c35d9cf924d01633c6c50d56f3a13b363b6ccef6a6937194fe71894d`.
All 28 sample checksums were verified with `shasum -a 256 -c SHA256SUMS`.

These are the requests, replies and refusals of `dnd.set` and `dnd.clear`,
the two operations that pause notices to an agent (Do not disturb) and end
that hold. A person's fleet or per-agent hold with no deadline omits
`until_ms`. It lasts until cleared. A timed hold has an explicit deadline.
The fleet view samples here use a retired operation's shape, as the
producer's README says; the layer rows inside them (`dnd_layers`,
`dnd_until_ms`) are the ones the app reads from the fleet watch today.

The eight samples added at `39fb38bbc8` are Sleep: `person-hold.json` and
`person-clear.json` set and end the person's claim on an Alfonso's
`move_hold` (scope `agent_move`, `until_ms` optional), `restart-hold.json`
and `restart-clear.json` do the same for a restart window's claim, and the
four `fleet-...` files show each state as the fleet watch's rows carry it
(`dnd_layers[].held_by`). An Alfonso stays asleep while any claim holds it.

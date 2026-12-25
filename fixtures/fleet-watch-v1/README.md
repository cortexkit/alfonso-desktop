# Entorhinal's watch samples

Copied unchanged from entorhinal's `test-vectors/fleet-watch-v1/` at tag
`fleet-watch-v1.3` (tag object `94bb953449f45a0b56a37f69a386cdc6d8730a04`,
commit `d81923a090525c80c98721bfb69e578ce7866221`). Only the three identity
watch records and the two location watch records are kept; each matches the
`SHA256SUMS` beside it, which is entorhinal's file cut to these five lines.

Each file is an array of served records `{op, request, principal, frames}`,
where `request` is the watch's params and each `StreamData` frame's `body` is
one notice, embedded byte for byte:

- `identity-resync.json`: a watch opened with no token answers with one
  `resync` notice naming the token to resume from, after a full read.
- `identity-changes.json`: a watch resumed from token `…:4` answers with one
  `changes` notice: one agent's updated identity record and one agent
  removed.
- `identity-resumed.json`: one subscription seen twice. Nothing arrives until
  an agent changes, then a `changes` notice carries it.
- `where-watch-hub.json`: `agent.where_watch` opened with empty params on a
  computer that shares the person's hub. It answers with one `resync` notice
  at once, and with another after a location update from another computer. A
  notice carries no places: it only says to read them again.
- `where-watch-archived.json`: the same watch when an Alfonso is archived.
  It is still only a `resync` notice; the archived place comes from reading
  `agent.where_many` again.

The principal in these records is Callosum's; the desktop opens the same watch
as a plain local caller, which entorhinal admits the same way.

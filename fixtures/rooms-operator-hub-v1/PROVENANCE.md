# Prefrontal's room replies while this computer's hub isn't working

- Producer: prefrontal, `test-vectors/rooms-operator-hub-v1/`
- Tag: `rooms-operator-hub-v1`, tag object
  `e6b8151024178264a54159be3ad7f0971ef23ca9`
- Commit: `de73a5b934cc0b06edb3da5d5b9729d72e14f55b`
- SHA-256 of the producer's `SHA256SUMS` file:
  `1d1fbbda64ae95e348062f9bbe8e639e3957a83d0b952b1bf7b94d5cbb9f471e`

The 20 JSON files, `SHA256SUMS` and the producer's `README.md` are copied
byte for byte. The README says what each file is.

What they show: a room list, a read of a shared room, and a change notice
of either one's watch carry `hub: {"state": …}` while the hub that orders
shared rooms' events isn't working (`not_set_up`, `unreachable`, `moving`),
and nothing when it works. A write of the person's that is still `sending`
then carries `waiting` with the same word. `unknown-state-fixture.json` is
written by hand with a made-up word, to pin that an unknown word is kept
and still means waiting.

Read by `hub_state` and the pending-entry readers in
`crates/wire/src/wire/rooms/shared.rs`.

The room's only member has `displayName: null`, which the room reader
reports as a member it can't read.

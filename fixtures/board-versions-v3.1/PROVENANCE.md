# Where these samples come from

Copied byte for byte from prefrontal's `test-vectors/board-versions-v3.1/` at
tag `board-versions-v3.1` (tag object
`afd1ba510928e11f64150a8e3b4041eb92452495`, commit
`c2bd2f594c14101190f9cd0d537d51fad5877253`).

All four JSON files match the `SHA256SUMS` beside them. That file's own
SHA-256 is
`d31d1a8b088a984eb1b599a6987fb4336532b96269494244ab0fd7bc98a259ee`.

They are prefrontal's board replies after boards moved to one per agent:
`board.state` carries an empty `roomId`, the head's current `sessionId` (its
agent id when it has no live session, as `state-no-session.json` shows),
`servedSeq`, and `lanes` beside `blocks`. The app reads `state.json` and
`state-no-session.json`; it makes no `board.versions` call and follows no
board watch, so `versions.json` and `watch.json` are kept only so the set is
whole.

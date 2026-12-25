# Where these samples come from

Copied byte for byte from prefrontal's `test-vectors/board-versions-v3/` at tag
`board-versions-v3` (tag object `c09af28835021b4a8b2be8e88116e716422b5b5a`,
commit `d4ac7dc00d6f467743ca262653fe1b4281f8e451`).

All five JSON files match the `SHA256SUMS` beside them. That file's own
SHA-256 is
`e8a35f84c1e2ef143a10a0704ce7c8465ce74d44497a78c51825bbb13c4287b8`.

They are prefrontal's board replies in their plain per-agent form: `board.state`
names the board by `agentId` and carries `laneBlocks`, with no `sessionId`,
`roomId` or `lanes`, and a row of `board.versions` has no `session`. The set
`board-versions-v3.1` beside this one is the same replies with those members
put back for readers that still needed them. This app reads `state.json`,
`state-runner.json`, `state-rotten-wait.json` and `unchanged.json`; it makes no
`board.versions` call, so `versions.json` is kept only so the set is whole.

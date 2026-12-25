# Entorhinal's agent move samples

Copied byte for byte from Agents and Projects (the `entorhinal` repository),
`test-vectors/agent-move-v1/` at the tag `agent-move-v1.1` (commit `f155b4c7`).
Entorhinal recorded them from its production handlers and move drivers for
`agent.move`, `agent.moves`, `agent.move_status`, `agent.move_abort`,
`agent.where` and `agent.where_watch`: 65 cases in `admission.json`,
`progress.json`, `outcomes.json` and `participant-refused.json`.

`README.md` is the producer's own description of the samples, copied with
them. `SHA256SUMS` is the tag's own, copied byte for byte; its SHA-256 digest
is `1abddffa82a9541915c395331df1b82a802c53717bbf393f3e2ed37d28837759`.

Run `shasum -a 256 -c SHA256SUMS` from this directory to check the samples.

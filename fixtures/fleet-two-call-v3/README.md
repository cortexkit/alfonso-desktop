# Fleet two-call vectors

Copied unchanged from `test-vectors/fleet-two-call-v3/` in the public
repository `cortexkit/prefrontal` at its first public commit
(`4932b9ae166cfa287625c9f1906719f7a6fd8648`). Each file matches the
`SHA256SUMS` beside it in that tree:

    982070b7c4cda7998054e342073fb9f4ad2cd7165ed359fdf55d215d0c8ce1bb  core-served.json
    829a229896ae5fb0ed997890e50422e1663e9d597e0af9980abf0aa9debdaabe  entorhinal-served.json

In this version a row no longer carries the registry's old `sleep` state: an
Alfonso that is held shows it only in its `dnd_layers`.

`core-served.json` records prefrontal-core's `fleet.status` handler serving a
full read, an unchanged read, an invalid request and an unready registry.
`entorhinal-served.json` records entorhinal's handlers, including
`agent.avatar_read`. Each record's `result` is the reply inside the success body, or its `error` the
refusal. Each row's `board` sums up its live lanes, and its `work` counts the
masons, sidekicks, consults and campaigns it has running. The contract is
prefrontal's `docs/contracts/fleet-two-call.md` on the same commit.

# Magic Context's user-command samples, version 10

Copied byte for byte from Magic Context's tag
`mc-user-commands-samples-v10` (magic-context commit `752e72b80f`).
`README.md` is the producer's own.

SHA-256 of the producer's `SHA256SUMS`:
`579513383575d2d44bccf687f571b1c9c589bdd70dbd6b733d2614b6f81efddc`.
All 54 JSON checksums were verified with `shasum -a 256 -c SHA256SUMS`.

Over v8, which this pin replaces: `describe.json` adds the Memory keeper, a task
that proposes changes to saved memories, and records a new digest. Both previews
of running a scheduled task now have new version tokens. The set also adds four
approval outcomes each for memory and note deletion.
`keeper-accept.json` and `keeper-keep.json` record agent tool calls, not commands
run from the sheet. The other 41 JSON samples are unchanged from v8.

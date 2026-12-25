# Prefrontal's ask append samples

Copied byte for byte from prefrontal's `test-vectors/ask-append-v1/` at tag
`ask-append-vectors-v1` (commit `7d3a686721fb8c8b9367b2a018ff36ec30341d99`). Every sample was checked
against the producer's `SHA256SUMS` before copying. That file's SHA-256
digest is `f4cd2e92ac751d1cfba3b8c4caf953f3d5c77daeb7d3c2e6656ab7807f6bd7b0`.

`SHA256SUMS` is copied unchanged and covers the three JSON files. The
producer's README is kept as `CORE-README.md`; it says where each file is
captured in prefrontal.

One append by an agent to an ask's thread: `input.json` is the `ask` tool
call's arguments, `reply.json` is the tool's reply as the chat holds it, and
`ask-get.json` is the ask read afterwards. The reply carries the thread's
new length only in its sentence ("clarification appended (2 thread
entries)"), which prefrontal keeps as a contract; the chat's "Wrote on an
ask" card reads the entry's place from it.

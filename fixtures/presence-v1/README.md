# Cingulate's presence/v1 vectors

Copied unchanged from cingulate's `crates/cingulate-vectors/presence-v1/` at
tag `presence-v1-v1.0` (commit `84b057d6fbaf308e941ae519303c9020cbf93a91`).
That tree's `SHA256SUMS` hashes to
`9bb85e38455bb6cb8ff1c42b294cd3b89081ce48cf11b0c6cedac702ce3ac5aa`, and these
files match its lines for them:

    aac72b123145f663e32e38b5ff6f9970e17c601d06445b81d03fae0ac9e10d7c  refuse-device-caller.json
    f7df00ed55b888c7040380b3ca5dc2c0925ab8756ed68a7cce17a98b0fee52b6  refuse-focus.json
    63cc0487d758097282fd3a7d763853b96109aa344d56cb1b9a68c011b1fd74f6  refuse-shows-inline.json
    2268b2a91fc503fe8503b95baa10861ca538ef1d5acbe0347ed6a755dd97ac10  refuse-state.json
    5c59b41b7105f3a770e1452b05c44195d53912cd1e0ee8732214047ddfc613a8  refuse-ttl-ms.json
    bc75d9d17b163984a63b006ca5e558e7a2c302f4f49a63d623df940f4c1bde38  report-desktop.json

Each file is one `presence.report` request with Cingulate's reply, as the
wire body's text with `{"result": ...}` or `{"error": ...}`: a computer app's
report while active with two Alfonsos in focus, and the refusals of a caller
that may not report and of an invalid state, focus, inline kind and time to
live. Cingulate's contract text is `docs/contracts/presence-v1.md` in the same
tree. The tree holds more vectors, for reading presence and for routing, which
only core reads.

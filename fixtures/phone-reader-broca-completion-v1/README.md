# Session details for a finished session

`01-old-session-details.json` is a `session.details` reply for a session on
harness `broca`: the model it ran on and the tokens it spent over its whole
session, with `reasoning_tokens` among them. It is the `{"result": ...}` body.

`01-old-session-details.request.json` is the request sent for it. That caller
added `sessionId` and `callerDirectory` to every request; this app sends only
`harness` and `session`. `sessionId`, `session` and `callerDirectory` were
replaced by invented values and a placeholder path here.

The replies' form was recorded from Chat Views. Every letter in the texts was replaced by `x` (capitals by `X`) in this repository, so the checksums are ours.

`SHA256SUMS` is this repository's manifest of every file in this folder except itself, including this README, and `crates/core/tests/pin_checksums.rs` pins it.

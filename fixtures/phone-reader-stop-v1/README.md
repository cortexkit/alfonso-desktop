# Stop samples

Stops of runs on harness `opencode`, with one refusal on harness `broca`:

- `50-stop-details` and `52-stop-details-running`: `session.details` before and
  during a turn. `sender.interrupt` is `true`, and while the turn runs
  `lastRun.state` is `"active"`.
- `51-stop-send`: the person's message that starts the turn, sent to
  `session.enqueue_user_message` with the session's harness.
- `53-stop` and `54-stop-repeat`: `session.stop` naming that run, and the same
  request again under the same `clientRequestId`. Both answer
  `{state: "stopped", runId}`.
- `55-stop-unknown-run`: a stop naming a run that isn't running answers `not_active`
  (`runId` `run_probe_unknown_000000` was already an invented id and is kept).
- `56-stop-broca`: a stop on a `broca` session is refused `unsupported`.
- `57-stop-newest-page-after` and `58-stop-details-after`: the newest page and the
  details afterwards, with `lastRun.state` `"cancelled"`.

For each case, `NN-name.request.json` holds the params sent and `NN-name.json` the
reply wrapped as `{"result": body}`; the refused case has
`56-stop-broca.refusal.json` and `.refusal.txt` instead. The `.timing.txt` files
record when each call was made and how long it took, not chat text. Error `code`
and `message` fields are kept as error codes. Session and run ids are invented.

The replies' form was recorded from Chat Views. Every letter in the texts was replaced by `x` (capitals by `X`) in this repository, so the checksums are ours.

`SHA256SUMS` is this repository's manifest of every file in this folder except itself, including this README, and `crates/core/tests/pin_checksums.rs` pins it.

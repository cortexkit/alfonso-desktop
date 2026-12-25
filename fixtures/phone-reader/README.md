# Session reader samples

Samples of Chat Views' `session.transcript_page`, `session.transcript_watch` and
claim answers, plus display watch notices, used by the transcript and step log
tests. The harness is `opencode` or `broca`, named in each file.

- `01-page-newest.reply.json`, `02-page-older.reply.json` and
  `04-claim-behind.reply.json` are success bodies wrapped as `{"result": ...}`;
  `06-watch-behind.notice-1.json` is a bare notice body, as a subscription delivers it.
- `newest-page-model.json`, `matched-claim-model.json` and `newest-page-network.json`
  are bare replies with `createdAtMs` and `network` on messages and `model` and
  `sender` on the page (`sender` says whether an app may send messages to the session).
- `opencode-newest.json` is a bare newest page whose `"acceptsAttachments"` is
  `"unknown"`, because the session's model could not be placed.
- `opencode-matched.json`, `opencode-diverged.json` and
  `opencode-cursor-expired.json` are bare answers to a claim: a `matched` answer
  names the oldest message it vouched for, a `diverged` answer's `resync` replaces
  held history from its first message on, and a `cursor_expired` answer's `resync`
  is a whole newest page.
- `opencode-failed-assistant.json` is a bare newest page whose failed replies each
  carry the error its harness stored, one per error name.
- `live-attach.notice-1.json`, `live-attach.notice-5.json` and
  `live-reattach.notice-1.json` are `session.display_watch` notices: a watch opens
  on a gap, reasoning arrives as its own part, and a watch opened again starts
  from a baseline carrying the text written so far.

Provider and module error names, messages and codes are kept as error codes so
tests of error handling can read them. Session and run ids are invented.

The replies' form was recorded from Chat Views. Every letter in the texts was replaced by `x` (capitals by `X`) in this repository, so the checksums are ours.

`SHA256SUMS` is this repository's manifest of every file in this folder except itself, including this README, and `crates/core/tests/pin_checksums.rs` pins it.

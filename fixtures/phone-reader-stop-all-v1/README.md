# Stop everything an Alfonso started

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-stop-all-v1/`, at the
annotated tag `phone-reader-stop-all-v1` (tag object
`4726542cdeda98dc3f6956bcfe03d5dd6f65f429`, commit
`9cea7baaf4873d703c196fafc071f9749a29f491`). Every JSON file matches the
`SHA256SUMS` beside it, whose own sha256 is
`87dc2953667ed0b96454a5cb0d388b84f8a6f57895612edaa8c65e3560d6e066`.

`session.stop_all {session, harness?, runId?, clientRequestId}` ends a chat's
running turn and asks every tool provider in the session's plan to stop or
pause what it runs for that session. The reply is the runner's: every provider
with `answered` (and its `items`, with `more` when it listed only some),
`no_answer`, `not_declared` or `unreachable`, and the runner's own `items`.
Each item has a `kind`, an optional `id`, a short `label` and an `outcome`:
`stopped`, `paused`, `already_finished` or `could_not_stop` with a `reason`.
A repeated `clientRequestId` gets the first reply.

`NN-*.request.json` is the app's request, `NN-*.json` the reply body, and
`NN-*.runner-request.json` what Occipital sent the runner, which the app never
sees.

- `01-full`: every provider answered: shell commands and a build stopped, a
  worker and a consult paused, a program already finished.
- `02-repeat`: the same request id again, answered with the first reply.
- `03-partial`: no `runId`; one command couldn't be stopped, core didn't
  answer, Cerebellum offers no such stop, the runner stopped its own item.
- `04-unsupported`: a runner that can't stop its tools' work.
- `05-not-authorized`: the plan grants this sender no interrupt.

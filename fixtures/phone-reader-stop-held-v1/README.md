# Stop on a run held on a tool result

Copied unchanged from occipital's `crates/occipital-app-reader/test-vectors/`,
from `phone-reader-stop-held-v1`, at the annotated tag `phone-reader-stop-held-v1`
(tag object `f9b72ef50aafe9dae35f7524354477ca17e5e5e0`, commit
`113d04baea1f44d1156755697baafa4cf2e42215`).

Each file matches the set's `SHA256SUMS`, whose own sha256 is:

    cc09954073706aa913664f9b0f863504238dcb3838cd4ae20c690c0b89455aa4  SHA256SUMS

Occipital recorded them through its real handlers, on an Alfonso's own chat
hosted by Broca, whose run waited on a `bash` result that was never coming
back:

- `60-held-details`: `session.details` with `lastRun {state: "paused", reason: "tool_held"}` and `sender.interrupt: true`.
- `61-held-stop`: the apps' `session.stop` for that run, answered `stopped`.
- `62-held-details-after`: the next run, `active`, started by the messages queued behind the held one.

`a_run_held_on_a_tool_result_is_offered_for_stop_as_occipital_recorded` in
`crates/wire/src/wire/transcript.rs` decodes them.

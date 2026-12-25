# How a message is delivered: steer, queue and interrupt

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-send-modes-v1/`, at the
annotated tag `phone-reader-send-modes-v1` (tag object
`6eb405dc6b1d58cad27a04875f0b75c412d9f1fe`, commit `c0fbf299dab526b7cee675c47fde89423e3f61bf`). Every
JSON file matches the `SHA256SUMS` beside it, whose own sha256 is
`a70adf6a0cd0370bbbfb58078106cabcca1fff695b806459e0058e3f360af95f`.

`session.enqueue_user_message` takes an optional `mode`. Absent means
`queue`: the message waits and starts the next turn when the current one
ends. `steer` adds it to the running turn at its next step, or starts a turn
when none runs. `interrupt` ends the running turn and starts one with the
message, where the session's grant allows it. A retry under the same
`clientMessageId` must repeat the first mode, or Occipital refuses it
`client_message_id_conflict` (`03`).

The `.runner-send.json` files show what Occipital passed to the runner; the
app never sees them. The app's requests also carry `harness`, which these
recordings, made against one test runner, leave out.

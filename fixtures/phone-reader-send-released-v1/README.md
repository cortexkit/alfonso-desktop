# A message sent to a chat that is being deleted

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-send-released-v1/`, at
the tag `phone-reader-send-released-v1` (commit
`cd2fc2dc7ca916b293cd6ad93cfe04177da7abbc`). Every file matches the
`SHA256SUMS` beside it, whose own sha256 is:

    3b4598119561bed377a2d23711b5bbad4f18257a5381b1991263f3e384b56758  SHA256SUMS

Occipital's set has no README of its own; this one is the app's.

A chat's owner can release it: the chat then takes no new message and is
deleted later. Occipital refuses a message sent to such a chat with
`session_released`. Each `.json` is that refusal as the app receives it, and
each `.request.json` the send it answers:

- `01-send-released`: the refusal names the earliest time the chat is
  deleted, `detail.deleteAfterMs`, in Unix milliseconds.
- `02-send-released-no-time`: the runner named no time.

The refusal is final. The app keeps the message's words for the person to
edit or delete, says the chat is ending, and never sends it again: a message
sent after the deletion would start an empty chat under the old name.

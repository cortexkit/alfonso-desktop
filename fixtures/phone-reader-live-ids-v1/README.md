# A reply streamed under a key its stored copy never carries

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-live-ids-v1/`, at the
annotated tag `occipital-reader-samples-v1` (tag object
`8496f7f8993badd0cc417cac7ee3d15d7adfb8a2`, commit
`0bc1e90c853cb1175c0216d4711c1e6b25f8ffff`). Every file matches the
`SHA256SUMS` beside it, whose own sha256 the tag message lists:

    69088e6a96d340f09a5d93e3f4dce3e421a1ae0160fd1ecdf12e1ad23946f5ae  phone-reader-live-ids-v1/SHA256SUMS

A Pi head's host names a message only when it stores it, so its runner
streams the words under a key of its own (`live-7f3a` here) and Occipital
keeps that key as `messageID` for the whole message, even for words the
runner sends after storing it as `m41`. The stored page never carries the
key, so an app hands the words over to the stored copy by matching them. A
message named when it's created, as every OpenCode and Broca message is,
streams under its own id as before.

Occipital built these from a runner's own events. Each `.json` is the read's
`{"result": …}`, which has the shape a watch notice has, and each
`.request.json` the request:

- `01-unstored-message-cold`: a cold read while the message streams
  unstored: its words so far under `live-7f3a`.
- `02-unstored-message-frames`: the same words as frames.
- `03-stored-then-ended`: the runner stores the message as `m41` and sends
  one more word, still shown under `live-7f3a`, then its `display_end`.
- `04-next-message-and-run-end`: the run's next message, named at creation,
  streams under its id `m42`, then the run's `display_end`.

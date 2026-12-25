# Provenance

Chat Views' (Occipital's) replies to `session.transcript_page` for a chat
holding a stored steer and a stored queued message, from Chat Views' tag
`phone-reader-steer-stored-v1` at commit `9f74875f` on its main. The files were
copied byte for byte. Chat Views' real handlers served them from Model Runner's
(Broca's) own recording
`crates/occipital-module/tests/data/broca-steer-stored-v1.2/`, made on the path
a real head takes: Agent Coordination (Prefrontal) owns the head and starts the
turn.

- sha256 of `SHA256SUMS`: `98a70dace62756bef0bae83cfb950e3d694de536751d0bda7fd4944f27ac2431`
- sha256 of `README.md` (not listed in `SHA256SUMS`):
  `700d524637dfcfc6ea22b36d92487351aec38dea07e775361441c46dc68c211a`

`shasum -a 256 -c SHA256SUMS` passed before the copy was committed. `README.md`
is the producer's own. The desktop's `pin_checksums` test pins `SHA256SUMS` and
`README.md` to the digests above.

Each reply is wrapped in `{"result": …}`, the shape live replies take, and
each request is beside its reply as `<name>.request.json`.

Read by `crates/wire/src/wire/outbox/steer_stored_tests.rs`, which replays
both pages through the transcript reader and checks that the app's copy of a
sent message is found stored by its `clientMessageId`, in the live window or
in the Simple history before it.

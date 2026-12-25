# desktop-voice-message-v1

Copied byte for byte from Colliculus' `samples/desktop-voice-message/` at the
annotated tag `desktop-voice-message-v1` (tag object
`af3532b008257c22930c248ee3ab1852a4d7b4bb`, commit
`8c7220456d4053eceba91fa14d349bda657e44af`). Every producer file was checked
with `shasum -a 256 -c SHA256SUMS` before this pin README was added. The
manifest's own SHA-256 is
`9be97f274c7dac57dd9d06de6c6bb8021a912eb4625e552eb0e6aca9e6652721`.
Colliculus' original README is kept as `COLLICULUS-README.md`; the unchanged
manifest names it `README.md`. This pin README is local documentation, not part
of that manifest.

Each JSON file is one exchange between the desktop app and Colliculus (Voice &
Media): `request` is the body the app sends, `frame` names the reply frame, and
`answer` is its body as on the wire, `{"result": ...}` for a response and a
bare `{code, message, detail}` for an error. The framed upload append carries a
JSON `head` and the base64 of its raw payload.

Core's voice tests (`crates/core/src/wire/voice/tests.rs`) build each request
the app sends and compare it with the sample, and decode every answer:
the bias pack and its privacy (`context_full`) and the refusal without the
desktop app's mark (`context_refused_plain_direct`), the upload's begin, framed
append, status and commit, the job's submit with its refusals, every status,
and the result, finished with words, not yet done, and with no speech.

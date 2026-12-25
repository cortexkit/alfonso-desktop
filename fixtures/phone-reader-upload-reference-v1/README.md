# Upload reference samples

An upload of a 70-byte PNG named `probe-image.png` to a session on harness
`opencode`, followed by a message naming the placed file:

- `10-head-upload-begin` (`.request.json` and `.json`): `upload.begin`. The PNG's
  bytes are not in this set, only their sha256 digest and size (70), which still fit.
- `11-head-upload-chunk`: `upload.chunk`. The piece's bytes went as the framed
  call's raw payload and are kept only as their digest in
  `11-head-upload-chunk.payload-sha256.txt`.
- `12-head-upload-finish`: `upload.finish` with the path the file was placed at.
- `13-head-send`: `session.enqueue_user_message` whose `text` is what was typed,
  a blank line, then `Uploaded file: ` and the placed file's path.

Each `.request.json` holds bare params; each reply is wrapped in `{"result": ...}`.
`result.path` in `12-head-upload-finish.json` and the path after `Uploaded file: `
in `13-head-send.request.json` are both replaced by `/home/ada/garden/probe-image.png`
so they still name the same file, and the typed part of the message is blanked.

The replies' form was recorded from Chat Views. Every letter in the texts was replaced by `x` (capitals by `X`) in this repository, so the checksums are ours.

`SHA256SUMS` is this repository's manifest of every file in this folder except itself, including this README, and `crates/core/tests/pin_checksums.rs` pins it.

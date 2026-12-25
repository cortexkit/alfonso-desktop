# Upload samples

`upload.status` partway through an upload (`09-chunked-status-partway`,
`committed` 1,048,576) and three refusals, each `{code, message, detail}` as the
module sent it:

- `19-aborted-chunk-offset-gap` (`offset_gap`): a piece past the bytes held.
- `20-aborted-finish-incomplete` (`checksum_mismatch`): finishing before every
  declared byte arrived.
- `23-begin-too-large` (`upload_too_large`): a file over the reader's 2 GiB limit.

Only these cases of a larger set are kept here. Refusal `code`, `message` and
`detail` fields are error codes and their details, left unchanged; file sizes in
them are upload sizes, not chat text sizes. Session ids are invented.

The replies' form was recorded from Chat Views. Every letter in the texts was replaced by `x` (capitals by `X`) in this repository, so the checksums are ours.

`SHA256SUMS` is this repository's manifest of every file in this folder except itself, including this README, and `crates/core/tests/pin_checksums.rs` pins it.

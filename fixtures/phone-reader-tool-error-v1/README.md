# A failed tool call on a Broca page

`10-broca-newest-page.json` is a newest page from harness `broca` whose `read` of
a missing file failed. Such a page marks a failed tool call only with
`isError: true`: its tool parts carry no `status`. A `bash` call that exits
non-zero is not marked `isError`; its output is the answer.
`10-broca-newest-page.request.json` is the request for that page. Only this case
of a larger set is kept here.

The failing call's `path` input and the session id were replaced by a placeholder
path and an invented id here; tool names and `isError` are unchanged.

The replies' form was recorded from Chat Views. Every letter in the texts was replaced by `x` (capitals by `X`) in this repository, so the checksums are ours.

`SHA256SUMS` is this repository's manifest of every file in this folder except itself, including this README, and `crates/core/tests/pin_checksums.rs` pins it.

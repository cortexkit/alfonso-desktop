# Core's attachment upload samples

Copied unchanged from prefrontal's `test-vectors/attachment-upload-v1/` at tag
`attachment-upload-vectors-v1.1` (commit `e7595c0ff1`), with the `SHA256SUMS`
beside them (its own SHA-256 begins with `4b70e4a6`); every sample here
matches it. The samples of the earlier tag
`attachment-upload-vectors-v1` are all in it, unchanged but for the words of
one refusal.

Each file holds a `request` (method and params), core's `reply`, and
`outcome`, which says whether the reply is a handler result or a
`{code, message}` refusal. `outcome` and `now_ms` describe the sample and
are not sent. On the wire a result arrives wrapped in `{"result": ...}`, and a
refusal as an error frame.

The app's tests use the five-byte upload of `hello` (`01-begin`,
`03-append`, `04-status-after-append`, `05-commit`) to pin each request and
read each reply, plus three of the other cases: an incomplete commit, which
is a result with `committed: false` rather than a refusal
(`refused-commit-gap`), an expired upload's status (`expired-status`), and a
refusal for a file over core's limit (`refused-begin-too-large`).
A file that arrived damaged is sent whole again under the same upload
(`digest-mismatch-…-again`, `digest-mismatch-status`), and an upload can have
larger pieces (`framed-begin`).

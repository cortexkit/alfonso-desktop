# Callosum's rename samples

Copied unchanged from callosum's `test-vectors/rename-ops-v1/` at the tag
`rename-ops-vectors-v1.0` (tag object
`1aca0a6570f00849adf054b356083890240e5704`, commit
`60f35962c01ca0a60a65c6c13e0fe5451b8e56db`). It matches the `SHA256SUMS`
beside it in that tree:

    0f3f1c1bb9d91f46f27cb9464352a84b5581ad597e3018e184e3014341661d3b  ops.json

Each case is a `callosum.rename` request to callosum's real handler, from a
caller the daemon stamped direct or from one it did not, and either the
`reply` callosum sends, bare (the name it now holds), or the `error` it
refuses with. The app decides on `error.code`, and for `fed_rename_refused`
on `error.detail.reason` (`invalid_name`, `cloud_refused` or
`cloud_unsupported`); the messages are examples, not identifiers. A name is
1 to 64 bytes of UTF-8 without control characters, surrogates or `|`, sent
exactly as typed: callosum doesn't trim or normalize it, and neither may the
app.

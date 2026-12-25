# Core's file reader vectors

Copied unchanged from core's repository, CortexKit's prefrontal, from its
`test-vectors/operator-file-read-v1/` at tag
`operator-file-read-vectors-v1.1` (commit `e7595c0ff1`), with the `SHA256SUMS`
beside them (its SHA-256 begins with `7ed9c960`). Every sample matches the
corresponding entry in `SHA256SUMS`.

Each file holds an `operator.file_read` or `operator.file_status` request and
core's reply as its exact text. `$FIXTURE_ROOT` in a request path stands for
the scratch folder core's test read from. The app uses that first read for the
file's size and digest. `range-*` captures show `operator.file_read_range`
responses: the JSON records the frame flags and either an error or the name
of a `.bin` file containing the raw body.

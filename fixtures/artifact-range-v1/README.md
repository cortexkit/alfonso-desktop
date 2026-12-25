# Core's artifact range vectors

Copied unchanged from prefrontal's `test-vectors/artifact-range-v1/` at tag
`artifact-range-vectors-v1` (commit `571876eb8401f8f9657ce65c375ec5bbfc5ff418`). They match the
`SHA256SUMS` beside them in that tree:

    9d47015a4f3e0d9ca1e8313496c1f46fe9787a8494c7f85f1c9974cd40be0dee  full-range.json
    1113dbd6410c43decddf1cd9ffc51cc05ad71a05c5a797683fd23cb94c0ac513  last-range.json
    d22d6d8b18771ab64d93cdf8d74a2eecf22bccd9009e4db6a136156c4517d886  stat-sealed.json

An `artifact.stat` request and core's reply with a sealed file's size, type
and SHA-256; a full one-megabyte `artifact.read_range` request by artifact
id; and the last range of a file attached to a question, read through the
question (`requestID` and `index`). The ranges' raw bytes are in the `.bin`
files beside them in that tree, not copied, since the app's tests check only
the requests. The tree holds more vectors, which this app's tests
do not use.

# Core's review snapshot vectors

Copied unchanged from prefrontal's `test-vectors/review-snapshots-v1/` at tag
`review-snapshots-vectors-v1` (commit `885ae4d4bcd527749afea4c77e97974609811a09`). It matches the
`SHA256SUMS` beside it in that tree:

    c1e7a6d6d08106af1a8e648a27e37d855c10e5814bbc10917e305692a42b0bfa  review-get.json

`review.get` of one file review's five rounds: a stored copy of the file, an
unchanged version that reuses that copy, a stored copy of a changed version, a
version too large to keep, and one core could not read. The tree also holds
the stored copy's bytes and its `artifact.stat` and `artifact.read_range`
replies, which this app's tests do not use.

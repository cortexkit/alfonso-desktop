# Core's review list vectors

Copied unchanged from prefrontal's `test-vectors/review-list-v1/` at tag
`review-list-vectors-v1` (commit `6eed5b2db4404b5c30cb70f573c0a58309d2b291`). They match the
`SHA256SUMS` beside them in that tree:

    9287c7586962afb17baa5f0b806196fa10dd5c55b9973634c537fb782c1c00f5  diff-row.json
    697452605d89e5243724fc7ccc5ecdc1402d20644a4ee60c634cd96734ab738d  first-page.json

Each holds a `review.list` request and core's reply, kept bare here and
wrapped in `{"result": ...}` on the wire: one Alfonso's open reviews, the
first a review of a file, and a review of a code change. The tree holds more
vectors, which this app's tests do not use.

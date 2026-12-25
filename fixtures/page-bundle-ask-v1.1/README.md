# Core's page.bundle samples, question form

Copied unchanged from prefrontal's `test-vectors/page-bundle-ask-v1.1/` at the
tag `page-bundle-ask-v1.1` (commit
`564e106845b96759be63e003ab0cb3aa046a415d`). That folder's `SHA256SUMS`
hashes to `a7f6a445cf382eb2e024a0cdd70915cfb9cf21b422b5d99320e7f1ca3cd7570f`,
and these files match it:

    1969f7f14172cb3da8a71cf1da231c929c32c002fd36034e7103dd8fdd5222ad  refused-ask-not-found.json
    53bdc3940e0ab2a1229b1ee383c8ced6001ccdf4665e88737cf2b7aa81eb8d9f  sibling-attachments.json

Only the samples `crates/wire/src/wire/page.rs` reads are copied. The request
names a question by its `requestID` and the HTML attachment by its place among
the question's attachments, as decimal text: `{ask, artifact}`. The reply and
the manifest have the same shape as the path form's.

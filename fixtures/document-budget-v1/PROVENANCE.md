# Provenance

Copied byte for byte from Fusiform's `test-vectors/document-budget-v1/` at the tag
`document-budget-v1` (commit `ac53a71a9038359e57829a0d90a30a531df5d15f`).
`shasum -a 256 -c SHA256SUMS` passes; the sha256 of `SHA256SUMS` is
`2f30fd10dab87dd24bc6c99e78a13fc8f74293a0fdea3462b93927f78bb9fff8`.

`limit.document_bytes_per_request` is the combined size of every file one request
may carry. Absent means unknown, never unlimited.

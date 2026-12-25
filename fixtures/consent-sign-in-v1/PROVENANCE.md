# Provenance

Copied byte for byte from Approvals (cingulate)'s `test-vectors/consent-sign-in-v1/`, as handed over
on 24 December 2026 for its version 0.74.0. The handover named no git tag or commit; the set's
`README.md` gives the command that regenerates it.

`README.md` and `SHA256SUMS` are the producer's, unchanged, and every file matched `SHA256SUMS`
before copying. The SHA-256 of `SHA256SUMS` itself is
`1dd4bcbbabef88f44e0b81d8f3cf997f26dbc0f80a341f170413aef4e3fcbcbc` (pinned in
`crates/core/tests/pin_checksums.rs`).

Every sample is about an MCP server. The second form of `signIn`, for Google Workspace and Slack,
is in [`consent-sign-in-v2`](../consent-sign-in-v2/).

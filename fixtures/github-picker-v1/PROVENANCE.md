# GitHub repository picker

`samples.json` and `SHA256SUMS` are byte-for-byte copies of the vault’s
`crates/credentials-module/tests/fixtures/github-picker-v1/` in `claustrum`
at tag `github-picker-v1` (tag object `44d3485b28a4a82fbd360046ac7fb1a0d79cd7e0`,
commit `c0b4d38a676a8edae5f6012d3eab0f1f9013833e`). The manifest digest is
in `crates/core/tests/pin_checksums.rs`.

Listing repositories reads metadata only. The repository examples use
installation 1102, whose separate installation example reports no file
access. Showing a repository in a list does not authorize a clone.

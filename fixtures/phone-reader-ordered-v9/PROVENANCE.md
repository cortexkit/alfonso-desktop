# Chat Views: ordered and plain streams

- Repository: `cortexkit/occipital`
- Tag: `phone-reader-ordered-v9`
- Commit: `15a1813ab85c90a3cefe8a59cef56ea99af42970`
- Source path: `crates/occipital-app-reader/test-vectors/phone-reader-ordered-v9/`
- SHA-256 of `SHA256SUMS`: `20dc96c5414ae3af4c0b73a78f99839c9cb72207e32fd4a4390b71564d0b0e0b`
- SHA-256 of `README.md` (outside the manifest): `a766423ed35bee02df6fd6de23615e66866e2e0628004960f3951450d3f7c6f7`

All 145 entries are unchanged copies. The `phone-reader-ordered-v7` samples
check that the same ordered streams still work when the mode is omitted.

It replaces `phone-reader-ordered-v8`, from which only
`plain-gap-03-watch-notice.json` differs: `withdrawn` and `frozen` name their
message there.

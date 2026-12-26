# A scan that says of each program by itself whether its chats could be listed

Magic Context's own recordings, from its tag `mc-import-scan-v4`
(`d50f6e370bf90a61475ad207ec31fac500eb59a5` in `cortexkit/magic-context`,
`crates/mc-module/testdata/mc-import-scan-v4/`). The set takes the place of
`mc-import-scan-v3` and adds the scan of a computer that has only
OpenCode 1, whose chats Third-Party Harnesses lists. `SHA256SUMS`, the four
replies and `README.md` are the producer's, byte for byte.

- sha256 of `SHA256SUMS`: `98e3338cd7fce20f75dd05aa4477bea9e901bf8ac422f66ae16f56f5e900995f`
- sha256 of the producer's `README.md`, which `SHA256SUMS` doesn't list:
  `7a5d0bd82effc0d0f26627d7a30dda219a73c1582f4cb4802f50849f2b021c18`

Read by `crates/wire/src/wire/mc_import/tests.rs`.

# phone-reader-account-pause-v1

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-account-pause-v1/` at
the annotated tag `phone-reader-account-pause-v1` (tag object
`036241a3a13e55749907cc3fb3776d3593f06bf5`, commit
`459b01e79cd1a45b112354e6deb854e3e1892a88`). Every file matches the folder's
`SHA256SUMS`, whose own sha256 is
`672b42abc8a8109ae251c14e9a93ec0cd837b5e4828a9d927dd367f1fdb47248`.
Occipital's own README, which is the spec, is `OCCI-README.md`.

A run Broca paused because its account is at its usage limit, as served on
`session.details`, the newest page and a claim's answer: `lastRun` with
`state: "paused"`, `reason: "account_limit"` and `resumeNotBeforeMs`, then
the same run finished. `crates/wire/src/wire/transcript.rs` decodes them.

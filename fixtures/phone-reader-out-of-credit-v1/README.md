# phone-reader-out-of-credit-v1

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-out-of-credit-v1/` at
the annotated tag `phone-reader-out-of-credit-v1` (tag object
`8b28194c3e633979afce5ab2527dc90f94a290f2`, commit
`b80228ab0656fac48a50498046879c768b908299`). Every file matches the folder's
`SHA256SUMS`, whose own sha256 is
`72961b4ae108a730f94044df16f6a217aecf8738fb8c458daee078f2a07bd61e`.
Occipital's own README, which is the spec, is `OCCI-README.md`.

A run that ended because the paid key's account has no credit left
(`lastRun.error.providerCode: "billing_exhausted"`), on details, the newest
page and a claim's answer, and a permanent error with no code.
`crates/wire/src/wire/transcript.rs` decodes them.

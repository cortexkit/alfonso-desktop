# phone-reader-run-awaits-v2

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-run-awaits-v2/` at
the annotated tag `phone-reader-run-awaits-v2` (tag object
`ce3542fd97e61a8f08a1db1800e085525c95e8a9`, commit
`0d5cd90fc8be387ff1dbafeb7b03afc98963b1d3`). Every file matches the folder's
`SHA256SUMS`, whose own sha256 is
`caea31ff7c9aaf048c82637cd629ba4f1a133b12268ff0d7519ffe192a1c06ec`.
Occipital's own README, which is the spec, is `OCCI-README.md`.

What a run waits on, as `session.details` serves it: `lastRun.awaits`, from
runner contract 0.8.45, for ten cases from an account wait to a party and an
action no app knows yet. v2 differs from v1 only in the host retry, which now
carries the host's own words as `awaits.message`, since Occipital passes the
words of every source the contract names. `crates/wire/src/wire/transcript.rs`
decodes them and words each wait from its fields.

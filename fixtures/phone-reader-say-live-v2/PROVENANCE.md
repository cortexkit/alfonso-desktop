# Live messages sent in one piece

Copied unchanged from `crates/occipital-app-reader/test-vectors/phone-reader-say-live-v2/`
in `cortexkit/occipital`, tag `phone-reader-say-live-v2` (tag object
`7b2ec8dca984289b23dfc9918ad4728ede0d686b`, commit
`7c844146c30e4a712faf816768bc27a1fc344397`). The SHA-256 of `SHA256SUMS`
is `d1a64e5341223ec6a735fd701a4d817b9de0fad48d2e44147a97e3af8a439d74`.

The v1 recordings exercise a watch that reopens with only unfinished text.
In v2 the baseline also includes messages whose tool calls have finished
but whose chat step has not yet been saved.

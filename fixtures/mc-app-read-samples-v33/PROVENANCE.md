# Desktop fixture pin

The producer's README.md and samples were copied byte for byte from Magic
Context's tag `mc-app-read-samples-v33` (ck-mc commit
`34d370ee31035fff43680120950d4b506b7ddf99`).

SHA-256 of the producer's `SHA256SUMS`:
`7ea3f172d302a481cbc11c7d08f4aad47dc7f05ff9e6107b5cfb175696ebaa7b`.
All sample checksums were verified with `shasum -a 256 -c SHA256SUMS`.

This set replaces the untagged v32 preview, which the app had pinned as
`mc-app-read-samples-v32-preview` and no longer keeps. Over v31, which stays
pinned beside it, it adds the `summarizer` section of `session_data.read`:
whether a chat's summarizer is idle, running, waiting or paused, what is
still unsummarized, and how far a "Summarize history" run has got. Over the
preview, `summarizer-paused.json` changed (a paused wrap-up with its retry
time), `summarizer-paused-until-passed.json` is gone (the read never serves
an elapsed retry time), and seven samples are new; the producer's README
lists them.

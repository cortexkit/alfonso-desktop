# Desktop fixture pin

The producer's README.md and samples were copied byte for byte from Magic
Context's tag `mc-app-read-samples-v31` (commit
`97cae47e8affa1d17bf9d5f0b6a228f632571908`), directory
`crates/mc-module/testdata/mc-app-read-samples-v31/`.

SHA-256 of the producer's `SHA256SUMS`:
`e75b33017cfbf727bf8d6fe6c14fbb86c8fb2d9372b776cdcd5b63f86336ebb0`.
All sample checksums were verified with `shasum -a 256 -c SHA256SUMS`.

Additive over v30, which stays pinned beside it: `notes-page-session.json`
reads one chat's notes with the whole chat reference, `runner` included, and
`notes-page-session-without-runner.json` is Magic Context's refusal of the
same request without `runner` (`invalid_params`, field `runner`).

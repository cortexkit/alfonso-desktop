# Ordered chat display samples

Copied unchanged from Occipital tag `phone-reader-ordered-v6`, commit
`6b1cc20565545bbf67eafe6deb282f50278d486d`, directory
`crates/occipital-app-reader/test-vectors/phone-reader-ordered-v6/`.
The producer's `SHA256SUMS` covers the 125 JSON files. Its own SHA-256 is
`4ba4a6d26e66c8752efcd8f2ca18756cdf24b594927e85aedd80a99eb2d47c83`.
The separate `README.md` has SHA-256
`6b02c71d41dc12e3ce963331b31f564a7558b8074ba707008acafc2c66422ee4`.

The README distinguishes Model Runner, Pi, Claude Code and OpenCode 2
recordings from examples built from the `llm-runner` 0.10.24 ordered
display contract. The desktop subscribes
with `session.display_watch`. After a restart it takes the new snapshot
instead of asking `session.display_read` to resume at a saved position.

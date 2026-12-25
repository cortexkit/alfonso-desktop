# Third-Party Harnesses: thalamus-server-marker-display-v1

Copied byte for byte from the sample set of Third-Party Harnesses (Thalamus).
No tag or commit names it; its `README.md` gives the command that regenerates
the samples on a build server. Every file matched the folder's `SHA256SUMS`
before copying, and that manifest's own sha256 is
`80f39f15d9870add617e9cd9c27b24f2957831affc2470aaca5d42f19bd170ee` (pinned in
`crates/core/tests/pin_checksums.rs`).

These are Thalamus's own shapes: a `session.read` entry with display facts and
the matching `session.history` display row. The desktop reads neither call.
It reads chats through Chat Views (`session.transcript_page`), whose served
form of the same two replies is `fixtures/phone-reader-server-fallback-v1`.
Tests compare the two sets so a change on either side shows.

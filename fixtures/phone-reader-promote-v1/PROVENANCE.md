# phone-reader-promote-v1 provenance

Copied byte for byte from Occipital tag `phone-reader-promote-v1`, commit
`fa212b1516f5bebc8dabcfdf3b6c6757b9241de6`, directory
`crates/occipital-app-reader/test-vectors/phone-reader-promote-v1/`.
`shasum -a 256 -c SHA256SUMS` verifies every file; `SHA256SUMS` itself is
`a5cbfc4f2b8c33563036a841bbec8b46cb4a5a109e875614e7eabb1f4a63dbd1`.

They are "Send now" (`session.promote_send`) as the apps send it, through
Occipital's own frame loop, and the replies: the four runner outcomes, a
repeat after a lost reply, and five refusals. The `*.runner-request.json`
files are what Occipital sends the runner; the app never sees them.

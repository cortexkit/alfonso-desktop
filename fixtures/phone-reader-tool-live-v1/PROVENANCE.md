# Live command replies

Chat Views (`cortexkit/occipital`), tag `phone-reader-tool-live-v1`, commit
`ac468a6bfcb192b23b099bc7bd390567b65a453c`, directory
`crates/occipital-app-reader/test-vectors/phone-reader-tool-live-v1/`.
The request and reply files match the producer's `SHA256SUMS`, whose
SHA-256 is `dbe7a38a326d6b83f4338f54c97882b25edfc4a649cc9035fc7fb0b0061d264f`.
Of its 22 files, the four of the live output (`06-watch-live` and
`07-detail-live`, each with its request) aren't kept here: nobody ever wrote live
output, and the app doesn't read it. `pin_checksums.rs` lists what is kept.
The pin mentioned in the README is the tool version identifier (`schemaPin`)
that links the call on the chat page to its entry in `display.views`.
Only this note is new.

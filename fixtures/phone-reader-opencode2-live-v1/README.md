# An OpenCode 2 reply streamed live, as the apps receive it

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-opencode2-live-v1/`, at
the annotated tag `phone-reader-opencode2-live-v1` (tag object
`763de8e41c1343f6527e46c4f8dab04fff28b4b8`, commit
`c2c1a02c18aac6953d5bea7989a8ea8b78217f66`); only the four watch notices the
app's tests use. Each file here matches the set's `SHA256SUMS`, copied beside
it, whose own sha256 is:

    7f1344bf8955f3e7cf2b13bbedac83c9d4b7b0fa63c78ddc054a4e445d92265c  phone-reader-opencode2-live-v1/SHA256SUMS

The watch was opened on an idle chat before the run began, so the first
notice is a lone `display_gap`. Two batched notices then carry the reply's
text frames, each stamped with `richUi` (dialect `1.0`, the catalog 1.0
digest), and the last holds two `display_end` frames, the message's and the
run's. The text is invented.

# Prefrontal's work.row samples

Copied byte for byte from Prefrontal's `test-vectors/work-row-v1/` at
lightweight tag `work-row-v1.3` (commit
`b06f517bbb9340806e00460b3b23b8586eaffac6`).
Every sample was checked against the producer's `SHA256SUMS`, whose SHA-256 is
`688d835c4679f4d6e367037ea9f51a39b312b0c09cda9abdf1284af7186e1aa5`.

`CORE-README.md` is the producer's README, copied unchanged.

The app does not call `work.row` yet; the tests read its replies with the
delegated-work row decoder. The spending-limit cases include both a pause
with a card and one without.

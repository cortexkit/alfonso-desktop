Copied byte for byte from Cingulate (the Approvals module) at tag
`secret-use-fleet-statements-v1.3` (tag object `02ca1980`, commit `2cd001be`).
Every file passed
`shasum -a256 -c SHA256SUMS` before the copy. The producer's `SHA256SUMS`
covers the README and every JSON recording; the desktop check pins the
manifest. Every v1.2 recording is byte-identical here; v1.3 adds
`v4-unsigned-answer.json` and `v4-unsigned-get.json`, which this app, an older
reader of v4 cards that never answers one, doesn't replay.

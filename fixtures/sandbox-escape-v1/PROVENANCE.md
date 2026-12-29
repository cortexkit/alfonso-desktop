# Provenance

Cingulate's samples for the approval card that runs one command outside the
sandbox (`kind: "sandbox_escape"`), copied byte for byte from
`test-vectors/sandbox-escape-v1/`. The set is the one that becomes the tag
`sandbox-escape-v1.4`; it was handed over on 26 December 2026, before that tag
was made. `always.json`, `cases.json` and `development.json` are those of the
tag `sandbox-escape-v1.3` (commit `b31c671b`). `always.json` records the card's
third answer, "Always allow these programs for this project", and
`partly-read.json` the note under a command that Code Tools couldn't read whole.

`SHA256SUMS` is Cingulate's own (its SHA-256 is
`06506088b3d77c92120bf2eb024b0a602662d7cbb862d09ff6fae452c6053bcf`) and covers
`always.json`, `cases.json`, `development.json`, `partly-read.json` and
`README.md`. Check the copy with `shasum -a 256 -c SHA256SUMS` in this folder.

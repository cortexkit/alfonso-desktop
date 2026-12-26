# Provenance

Cingulate's samples for the approval card that runs one command outside the
sandbox (`kind: "sandbox_escape"`), copied byte for byte from
`test-vectors/sandbox-escape-v1/` at tag `sandbox-escape-v1.3`
(commit `b31c671b`). `always.json` records the card's
third answer, "Always allow these programs for this project".

`SHA256SUMS` is Cingulate's own (its SHA-256 is
`d871fe0f9bf96a736d99a96629c97d6070fb0885617be0be16fd8916e5a85593`) and covers
`always.json`, `cases.json`, `development.json` and `README.md`. Check the
copy with `shasum -a 256 -c SHA256SUMS` in this folder.

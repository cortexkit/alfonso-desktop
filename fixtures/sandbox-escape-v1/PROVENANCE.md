# Provenance

Cingulate's samples for the approval card that runs one command outside the
sandbox (`kind: "sandbox_escape"`), copied byte for byte from
`test-vectors/sandbox-escape-v1/` at tag `sandbox-escape-v1.2`
(commit `01105f8`). `always.json` records the card's
third answer, "Always allow these programs for this project".

`SHA256SUMS` is Cingulate's own (its SHA-256 is
`e73659870db2206e60462f4caa6f402c21730ae74205d2136c2b8721b2a334d2`) and covers
`always.json`, `cases.json`, `development.json` and `README.md`. Check the
copy with `shasum -a 256 -c SHA256SUMS` in this folder.

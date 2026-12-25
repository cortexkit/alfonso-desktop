# Source

Repository: CortexKit/subconscious, `vectors/supervisor-health-v1/`.

- Annotated tag: `supervisor-health-v1-v1.1` (tag object
  `d53e79b671805e06cd630e3ead56c4076aa8c127`)
- Commit: `7a992b76e32501aaa3c9f69cf26d630c017499b7`
- `SHA256SUMS` sha256:
  `ff20d666440ea0add846350c0b1219aa5fa95479257f426910a9447cf1a96aa9`

Every file is copied byte for byte and checks against `SHA256SUMS`. Each
`.jsonl` file holds a control request body and the daemon's reply body, one
per line (see `README.md`). Since `v1.1` a health entry may carry `summary`,
one plain sentence for a person, and `probe-*` show the single-module probe. The status bar's module counts are tested against
the reply lines in `crates/wire/src/wire/health.rs`.

# Where these samples come from

`facts.json` is copied unchanged from commons'
`crates/cortexkit-role-user-commands/test-vectors/user-commands-v1/` at the
annotated tag `cortexkit-role-user-commands-v0.1.3` (commit `65e8979f`), the
release this app depends on. `SHA256SUMS` is that folder's own list, whose
sha256 is `f78b2ba43ed1253e859c0dbe45dea6571a3595d553490b84292e2c15f3712041`;
`facts.json` matches its line there. The folder's other files aren't copied.

Each case is one command-preview fact: a valid one names the words and tone
every app must give it (`expected_wording`, `expected_tone`), an invalid one
the refusal.

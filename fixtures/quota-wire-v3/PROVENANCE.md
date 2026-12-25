# insula's saved-reset wire vectors, v3: Claude resets by kind

Copied unchanged from insula's `test-vectors/quota-wire-v3/` at the annotated
tag `quota-phone-v3.1` (tag object `499cb4db1111e10e0331fa01000596452c02c572`,
commit `b4c37fc314eec2fbccdd95184a0050bd15513f48`). Every file matches the
folder's `SHA256SUMS`, whose own sha256 is
`18576574f5b36851da1e8a6503ac1d93513e4c71225a3c45058122df730a6982`.
v3.1 adds `redeemed_at` to every success reply and `success-replay.json`, a
replay of an already-decided request, which the app reads as an earlier
reset finishing when that time is well before the press.
insula's own README is `README.md`.

A Claude account's `savedResets.kinds`, the `usage.use_saved_reset` request
naming a `kind`, and its answers: a reset, Anthropic's cooldown
(`recently_reset` with `detail.cooldown_until`), Anthropic's refusal
(`provider_refused` with `detail.result` and `detail.reason`), and a request
without a kind. `crates/wire/src/wire/saved_reset.rs` decodes them.

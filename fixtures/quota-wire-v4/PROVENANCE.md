# insula's quota wire vectors, v4: one Codex row per person

Copied unchanged from insula's `test-vectors/quota-wire-v4/` at the annotated
tag `quota-wire-v4` (tag object `2823ae3f7395a587e1c181feea70198c4318eade`,
commit `8c42b78a93c77ba0a0b708c2f552f57973312da5`). Every file matches the
folder's `SHA256SUMS`, whose own sha256 is
`8aa73727436a7d653f14e3689cbb082d60653f1407530f0609c8d07bf09caee3`.
insula's own README is `README.md`.

Two people in one ChatGPT Business workspace, each with their own Codex
allowance: `usage.get` serves one row per person, with the same `account`
and their own `personId` (`cortexkit-provider-usage` 0.18.0's
`ProviderUsage.person_id`), or one row without `personId` while any sign-in
of the workspace has no person yet. `usage.use_saved_reset` names the seat
with `params.person_id`; insula refuses a request without it while the
workspace has two known people (`person_required`), and one naming a person
on a workspace it serves as one row (`unknown_account`).
`crates/wire/src/wire/quota.rs`, `crates/wire/src/wire/saved_reset.rs` and
`crates/core/src/panes/quotas.rs` read them.

# spend-multiplier-report-v3

Copied unchanged from astrocyte's
`crates/astrocyte-module/test-vectors/spend-multiplier-report-v3/` at the tag
`spend-multiplier-report-v3` (commit
`a37618ae5acf6be771fee8517741c411837ec095`). Every producer file was verified
with `shasum -a 256 -c SHA256SUMS` before adding this provenance README.
The manifest's own SHA-256 is
`fd436b568b71f0e42006a628537cf8b9acdfb0f3ee6241dd473337445a0271b6`.
Astrocyte's original README is preserved as `ASTRO-README.md`; the unchanged
manifest names it `README.md`.

What this set adds to `spend-multiplier-report-v1`, which stays pinned for the
replies of an Astrocyte from before it:

- `latest` and `series` hold one head for each limit of a plan, not one for
  each plan. A head names its limit with `window_pool_key`, says what the
  limit counts with `pool_scope` ("all", "subset", or null on history from
  before scopes were stored) and `pool_models` (catalog ids; null for an
  all-models limit and for a subset whose list isn't known), and its period
  with `window_minutes`.
- `pool_id` is the vendor's name for the counter, an id and not wording. The
  app names a limit by what it counts.
- One call can count against several limits of a plan, so heads of one plan
  are never added. A plan with no "all" head has no figure for the whole plan.
- Every measured head of a plan carries the plan's whole `fee_paid_nanos`. A
  limit that isn't measured yet (`pool-heads.json`, Gemini Preview) has null
  ratios and a fee of 0.
- `fee_api_nanos` is the fee ratio's numerator: what the limit's calls would
  cost at API list rates over the fee window. The app shows the served ratio.

The app reads `pool-heads.json` and `legacy-only.json`. The `kv-*` files and
`bus-keys.json` are Astrocyte's key-value rows for routing; the app reads none
of them and keeps them only so the manifest verifies.

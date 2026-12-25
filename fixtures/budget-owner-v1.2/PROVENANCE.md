# budget-owner-v1.2

Copied byte for byte from the Spending Tracker's (Astrocyte's)
`crates/astrocyte-module/test-vectors/budget-owner-v1/` at lightweight tag
`budget-owner-v1.2` (commit `b7c952ed5829d5e643c1d30c0694ee769db461bc`).
Every sample was checked against the producer's `SHA256SUMS`, whose SHA-256 is
`73c9a8db18ead3b59406409a020db202b60f682d42306397cd48cf23d88a1bdf`.
`README.md` is the producer's README, copied unchanged; the producer's
manifest doesn't list it.

The contract for these samples is the "Spend limits" part of Astrocyte's
`docs/module-surface.md` at the same tag. The app reads `spend.limits.status`,
`spend.limits.events` and `spend.limits.subscribe` from them for the Spending
page, and draws the approval card the Spending Tracker files from
`card-consent-request.json` and `card-consent-request-overall.json`.

# analytics-quota-history-v1

Copied unchanged from astrocyte's
`crates/astrocyte-module/test-vectors/analytics-quota-history-v1/` at
the annotated tag `analytics-quota-history-v1` (tag object
`fa662b52227f51353bb97099e9e6b46df983df1b`, commit
`6834a589f5937266237987a397b85f544833ab8d`). Every producer file was verified
with `shasum -a 256 -c SHA256SUMS` before adding this provenance README.
The manifest's own SHA-256 is
`de02e76ef367081e0ab3d4aa1bb0c05a53dec7fe83be2d6db56a23a5a133d619`.
Astrocyte's original README is preserved as `ASTRO-README.md`; the unchanged
manifest names it `README.md`.

The set holds synthetic `spend.quota.history` response bodies from the real
handler: hourly account windows and an account-less credential, raw percentages
above 100, a reset detected with the reading before the range, a filtered daily
reply, and refusals for invalid ranges, oversized widened ranges, an empty
provider filter, and malformed requests. Successes carry `result`; refusals
carry `error`. No requests are recorded in the samples. The contract is
`docs/module-surface.md` section 4.5 at the same tag.

# spend-multiplier-report-v1

Copied unchanged from astrocyte's
`crates/astrocyte-module/test-vectors/spend-multiplier-report-v1/` at
the annotated tag `spend-multiplier-report-v1` (tag object
`bfee40bccfecf29ae018b86554d525b2827f8ae3`, commit
`de51bc9977106c3b1a7e67e9280811fc92200c99`). Every producer file was verified
with `shasum -a 256 -c SHA256SUMS` before adding this provenance README.
The manifest's own SHA-256 is
`7cd898ad8098a4c685627bde6179de8146192cc6368ce2b6c52a610f709c8f54`.
Astrocyte's original README is preserved as `ASTRO-README.md`; the unchanged
manifest names it `README.md`.

The four synthetic `spend.multiplier.report` response bodies come from the
real dispatch: quota-unestablished, low-resolution, routing-eligible and
narrow-range. Each carries `result`, containing both `latest` and `series`.
The request members and reply contract are in `docs/module-surface.md`,
sections 2 and 4, at the same tag. `docs/subscription-multiplier.md` explains
the figures and eligibility reasons.

`latest` is independent of the request range. `series` selects interval ends
in `[from_ms,to_ms)` without widening; an observation day ends a trailing
seven-day interval at 00:00 UTC. These overlapping intervals are not additive.
The narrow request is `[691200000,691200001)`, retaining only the January 9
series head while keeping January 10 in `latest`.

`multiplier` is quota calibration, not the whole-fee multiple. In the
quota-unestablished sample it is null with eligibility reasons, while
`fee_multiplier` is numeric. `api_nanos` describes retained clean hours;
`fee_paid_nanos` is the whole observation interval's recurring fee. Preserve
the served ratios rather than deriving them from those differently scoped
figures. Low resolution is a flag; the samples have eligibility reasons and
error descriptions, but no separate low-resolution reasons or approximate
member. A numeric multiplier alone does not establish routing eligibility.

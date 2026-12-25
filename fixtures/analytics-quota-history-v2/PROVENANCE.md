# analytics-quota-history-v2

Copied unchanged from astrocyte's
`crates/astrocyte-module/test-vectors/analytics-quota-history-v2/` at the
annotated tag `analytics-quota-history-v2` (tag object
`5f578d35062ce3c6a07cd6e364fca43980c10448`, commit
`77c0544e5861322db5227e84105a1a6564237796`). Every file, including
Astrocyte's own `README.md`, verifies with `shasum -a 256 -c SHA256SUMS`, whose
own SHA-256 is
`6a9e9e88a47b4a054bc5ec2a3e37c091c16489b2eeec3eee13f54c08f6b57a53`.

Its replies have the same shape as `analytics-quota-history-v1`, the set
beside it. This version changes which drops count as resets: a reset is now a
window's reset time moving forward by more than ten minutes, so a one-point
drop in a rolling window is no longer one. The desktop draws reset marks from
this set.

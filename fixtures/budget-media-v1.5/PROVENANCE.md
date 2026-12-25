# One-off media allowances

Copied unchanged from `cortexkit/astrocyte`, tag `budget-media-v1.5`
(tag object `1cca22c6f99d6a80aedc56d58ed809fd9035bce1`, commit
`8b5683a641f65dd532f25820a5c0f5be37f8843d`), directory
`crates/astrocyte-module/test-vectors/budget-media-v1.5/`.
SHA-256 of `SHA256SUMS`: `02c57ce0bd9d9eb784c39397ac386887b35f4fa31237a7d1cd932a7546031c35`.

The saved rule, status and media check now report the same counting start
for a one-off allowance. The older `budget-media-v1.2` replies lack that
start, so they cannot confirm which allowance the balance belongs to.

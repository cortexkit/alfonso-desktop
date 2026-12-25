# Source

Pre-tag samples from insula (Usage Limits, the quota module): its `usage.get`
reply once it marks pools a provider doesn't measure, such as a Google
Workspace (enterprise) Antigravity login. No tag or commit names them yet.

Both samples are copied byte for byte. `SHA256SUMS` holds insula's checksums of
the two; one line, for a file not copied here, is left out.
`crates/core/tests/pin_checksums.rs` pins the list. When insula tags the
samples, they are vendored again from the tag under a tagged name, and this
folder is retired.

- `usage-get-unmetered.json`: two Antigravity accounts. One reports only
  `usage.unmeteredPools` (an `included` pool and a `pay_as_you_go` pool) and
  no window; the other reports one weekly window.
- `usage-get-unknown-charge.json`: one account whose only pool has a charge
  this app doesn't know (`future_kind`), read like `pay_as_you_go`.

Read by `crates/wire/src/wire/quota.rs`, `crates/core/src/panes/quotas.rs`
and the `usage-unmetered` scene in `src/main.rs`.

# Source

Repository: CortexKit/cingulate (Approvals), version 0.66.0.

- Tag: `permissions-save-unconfirmed-v1` (tag object `d309abf20a60974a64a1097b774b4d6be85176bb`)
- Commit: `3a1fe97daacbdd3a62d16d717a641aa361a30706`
- sha256 of `SHA256SUMS`: `bea8e5cec4a5c5d4e26305b4675d1687346ca767bb603209e3018dfd5a84d471`

`README.md`, `SHA256SUMS` and `cases.json` are copied byte for byte from the
tagged set, and `shasum -a 256 -c SHA256SUMS` passed there and here.
`crates/core/tests/pin_checksums.rs` checks the manifest, which covers the
other two files.

What they show: removing a rule while an email it permitted is still with
Apple Mail. The removal answers `pending` with a message, the row stays
listed with `revoke_pending`, and a later list no longer has it. Recorded
from Approvals' own handlers, with a stand-in for Browser and Computer Use.

Read by `crates/core/src/panes/permissions/tests/save_unconfirmed.rs`, which
replays every case, and by the window tests and the `permission-revoke-waits`
picture in `src/panes/permissions/`.

# Provenance

The vault's samples for an answer the desktop confirms with this computer's own
check, copied byte for byte from the `claustrum` repository at the tag `desktop-confirm-v1.3`
(commit `e01dcadc2b31f02567a1a4b833a08ef35c608879`), under `crates/credentials-module/tests/vectors/desktop-confirm-v1/`. They were recorded from the real handlers on
the trusted desktop route. The rules and the sentence table are in claustrum's
`docs/wire-contract-v1.md`, under "Desktop-confirmed answers".

Tag v1.1 added the producer's `README.md` and `SHA256SUMS` (sha256
`78426c1844a0da60526c826a14d520f929cb84ce9fa1164c4393202975fdc204`); the eight JSON files are
byte for byte those of v1.

Tag v1.3 (sha256 of `SHA256SUMS`: `b4301f9b661a4c99f223e32f4702121273e52689cc3d6239f44bd0c71079bee5`) adds `manifest.confirmed.json`,
`manifest.declined.json`, `manifest.card-ref.json` and `flow-allow.confirmed.json`, and
`allow.unstamped.json` now records the route's own refusal, `operator_carrier_required`,
as an error frame. The other files are byte for byte those of v1.1.

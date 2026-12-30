# Fleet secret-use status reads

`local-desktop-v4-ended.json` is copied byte for byte from the untagged
`secret-use-fleet-statements-v1.10-pretag` Approvals recordings, to be published
with Approvals 0.98.0. The supplied `SHA256SUMS` has SHA-256
`c1ee969a3b7e47180cd0fa41ae54f062816f2d7f1d6464a104d67324a0b4d0a4`.
Only the added recording is pinned here; the unchanged JSON recordings are
already pinned in [`secret-use-fleet-statements-v1.9`](../secret-use-fleet-statements-v1.9/).

The local desktop reads the same synthetic fleet filing after Allow, Decline,
withdrawal, expiry, and again after the ended card is no longer retained.
On withdrawn and expired cards, `answeredAtMs` records when the request ended;
it does not indicate that a person answered the card.

# Provenance

Copied byte for byte from Cingulate's `test-vectors/desktop-paired-vault-cards-v1/`
at tag `desktop-paired-vault-cards-v1.3` (commit
`3d8b7e7ca183f50def93f4e4d8f6aa1db2d3c4c8`). `SHA256SUMS` is the producer's
and covers every other file, `README.md` included; its SHA-256 is
`bbcc4473876fb78c439195b1168875e5258d5be5656f432d2900b540710deb71`.

These are the statement cards a paired desktop (`fed-app:` route) lists and
answers on another computer: secret use, vault access, settings plan, flow
install with secrets and recovery passkey. Each kind has a list with and
without the client feature, a get, an accepted answer with the daemon's
computer check, a declined check (the card stays pending) and the refusal on
a `fed-sim:` route, the simulated-peer route with the `sim` peer class (as
against `fed-app:`, the app route with the `app` peer class).

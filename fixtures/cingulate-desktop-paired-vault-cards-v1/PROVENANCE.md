# Provenance

Copied byte for byte from Cingulate's `test-vectors/desktop-paired-vault-cards-v1/`
at tag `desktop-paired-vault-cards-v1` (tag object
`029b9b42b22b8768e05957adc2cdf6baa9067616`, commit
`ca13d2bd5d39b1170fce8a2938c5031e73af0e74`). `SHA256SUMS` is the producer's
and covers every other file, `README.md` included.

These are the statement cards a paired desktop (`fed-app:` route) lists and
answers on another computer, served by Cingulate 0.42.0: secret use, vault
access, bot binding, broker action, settings plan, flow install with secrets
and recovery passkey. Each kind has a list with and without the client feature,
a get, an accepted answer with the daemon's computer check, a declined check
(the card stays pending) and the refusal on a `fed-sim:` route.

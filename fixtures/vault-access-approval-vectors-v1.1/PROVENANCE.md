# Provenance

Copied byte for byte from Claustrum's `crates/credentials-module/tests/vectors/vault-access-approval-vectors-v1/`
at tag `vault-access-approval-vectors-v1.4` (commit `b81d0ee5`, claustrum master); the folder keeps its
first pin's name so the tests' paths stay. v1.3 adds `login-providers.gateway.json`: `login.providers` with its
`gateway` member, the kinds and vendors the gateway form offers. Every file was checked against the producer's `SHA256SUMS`; that file's
SHA-256 digest is `781d360ab699feb2ce1c7ae723403d9b5cd27ccc7c61c5917fee19ec5a8adf63`. The producer's files
are unchanged. v1.4 accepts an approval dated up to two minutes before its request, for a device whose clock is behind.

The vault's `access.approve` requests and replies: signing, identical resends replaying the stored decision,
grants created before approval and already granted at apply.

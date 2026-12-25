# Provenance

Credential Vault (`claustrum`), the tag `this-computer-only-desktop-v1.2`, commit
`b81d0ee5`, recorded on 24 December 2026. The recordings show “This computer only” on the trusted Desktop
route for saved keys and secrets.

The SHA-256 of `SHA256SUMS` is
`56cda521a66943f768472f3d815ff0cb30a9086d215b2042dee2557be9549eb1`.

`pin_checksums` verifies the manifest and both files it lists. The tests in
`crates/catalog/src/sign_ins/state/tests/this_computer_only.rs` and its `changes`
module check the listings, requests and replies, including the four cases
where sync is off.

v1.1 changed only the words of the confirmations. v1.2 changes two answers,
`key.sync_conflict` and `secret.sync_conflict`: computers that saved different
values under one name each keep their own, where the vault refused before.

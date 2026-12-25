# Provenance

Pre-tag samples from Browser and Computer Use (Cerebellum): the ability access
set in which every operator `ability_access.list` result also gives
`grant_items.max`, the most abilities one `ability_access.grant` may name in
`params.items`, and in which Messages offers "All chats" or single people
(`management/messages/`, with synthetic names, numbers and addresses). Copied
byte for byte. No tag or commit names them yet; when Cerebellum tags them they
are vendored again from the tag under a tagged name, and this folder is
retired. `ability-access-v8` stays as it was: it pins an older Browser and
Computer Use whose list gives no `grant_items`.

- sha256 of `SHA256SUMS`: `b56a756cbb4deeb6c211a09d1dade405bc06da4a411e1d1352618cfb5da298d6`
- sha256 of the producer's `README.md`, which `SHA256SUMS` doesn't list:
  `28fed4fbf921e5ed6b4f1e78ceff818add5c8c6e93c371f28243035c275f0f97`

`shasum -a 256 -c SHA256SUMS` passed before the copy was committed. The core
crate's `pin_checksums` test pins `SHA256SUMS` and the README to the digests
above.

Read by the ability access list's reader tests
(`crates/wire/src/wire/ability_access/tests/grant_items.rs`), by the
Abilities tab's rules for Messages
(`crates/core/src/panes/persona_config/abilities/tests/messages.rs`) and by its
window tests for a Save of several grants, on this computer and on a paired
one.

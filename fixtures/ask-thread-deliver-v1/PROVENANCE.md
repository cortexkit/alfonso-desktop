# ask-thread-deliver-v1

Prefrontal's tagged samples of where core pushed each reply in an ask's thread,
and the revision it last pushed. Pinned byte for byte from prefrontal tag
`ask-thread-deliver-vectors-v1.1` (tag object `52c496b1e51b`, commit
`6fdc736a54da`), `test-vectors/ask-thread-deliver-v1/`. That tag differs from
`ask-thread-deliver-vectors-v1` in the two `revision-*` files: the ids in their
watch notices are in prefrontal's new order for waiting asks, by `askedAt` and
then by id. `PREFRONTAL-README.md` is that folder's README, and `SHA256SUMS` is
the tag's, which every JSON file here matches.

Each file holds a real `ask.get` reply (`get`) and the matching
`ask.watch_pending_for_user` change frame. The desktop's decoder reads both
(`crates/wire/src/wire/asks.rs`), and its notifier raises a notification only
for a reply or a form's further questions core pushed to the desktop
(`crates/core/src/wire/notify.rs`).

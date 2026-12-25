# Where these samples come from

Copied unchanged from Occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-read-cause-v1/` at tag
`phone-reader-read-cause-v1`, which names commit `f764180fe48cdbf435dc0ec502103e50f9efb064` directly. All 10
sample files match the producer's `SHA256SUMS`, whose SHA-256 is
`eac377fbf3ecffbf65a7955d0a09908d7740cda3f828290580059765ab68af94`. `OCCIPITAL-README.md` is the producer's
unchanged `README.md` under a new name; the producer's manifest does not list it.

The set shows what a chat read gets when the chat's runner can't serve it for a moment and says why.
The refusal's code stays `provider_unavailable`, which the app retries as before. When the runner gave
a short code as its reason, the refusal carries it as `detail.cause`: `key_unavailable` while Broca is
still loading the key that opens its chats after a restart, `credentials_unavailable` while the vault's
listing is away. A refusal with no cause, or with a cause that is not a short code, carries no `detail`.
The frame's `message` is the module's own text and is never shown.

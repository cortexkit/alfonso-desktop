# Where these samples come from

Copied unchanged from Occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-chat-not-readable-v1/` at tag
`phone-reader-chat-not-readable-v1`, which names commit `0eb5f3c2be7213856b9db87742586d0aa8d7ab9c` directly. All 10
sample files match the producer's `SHA256SUMS`, whose SHA-256 is
`68e8e05136d73ac9fc511f0ed3bfcf701bd60cad8b601865944689af4fed42a4`. `OCCIPITAL-README.md` is the producer's
unchanged `README.md` under a new name; the producer's manifest does not list it.

The set shows what a read of a chat gets when the chat's agent lets no app read it: the refusal's own
code is `chat_not_readable`, with no detail, on a newest page, on details, on an exact read and on the
opening of a transcript watch and of a display watch. Each frame stands beside its request. The refusal
is final: the app stops reading that chat and shows one line in its place. The frame's `message` is
the module's own text and is never shown.

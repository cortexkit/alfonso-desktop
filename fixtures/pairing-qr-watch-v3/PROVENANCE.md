# Provenance

Copied byte for byte from `cortexkit/callosum`, `test-vectors/pairing-qr-watch-v3/`,
before its tag. That tag is
`pairing-qr-watch-vectors-v3.0` (tag object
`27aab711e4211e93711558f552922c6e451f6f27`, commit
`8c79e2413f0b7bb668da2772cb8962917b494c94`, made on 24 December 2026): the tag
comes with today's version of Connected Devices, and its samples match this
copy byte for byte.

`README.md` and `SHA256SUMS` are the producer's, unchanged. The digest of
`SHA256SUMS` itself is
`388a735c5c9c1e36d4b2fbf407e276287ea8542f45adca647bd308e4d6cc3218`.

`events.json` keeps every case of `pairing-qr-watch-v1` unchanged and adds relay
notices and `claimed_already_paired` (`already_paired: true` on a device this
computer is paired with already). `confirm.json` holds seven replies of
`pairing_qr_confirm`: granted, wrong words, and each of the five reasons.

Used by the tests of Add a phone; replaces `fixtures/pairing-qr-watch-v1`.

**Tagged since:** `hello-identity-vectors-v4.0` of `callosum` (commit `c3dc90cc19eb109301bf540ddee4cd4dc145e0be`), folder `test-vectors/pairing-qr-watch-v3/`. Every file of the
producer here is the tag's, byte for byte; what the lines above say about a missing tag is history.

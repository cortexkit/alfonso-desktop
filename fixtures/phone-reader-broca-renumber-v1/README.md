# Occipital's samples of a Broca chat renumbered by runner contract 0.8

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-broca-renumber-v1/` at
the tag `phone-reader-broca-renumber-v1` (tag object `69f9fcce`, commit
`61be5502`). Every file matches that folder's `SHA256SUMS`, whose own SHA-256
is `00128ed720e8e687330361b7424071ddec26a77f30f4221651702c8d812b85d9`, as the
tag message names.

One chat Broca 0.3.306 wrote, read before and after Broca moved to runner
contract 0.8:

- `01-before-newest-page`: messages `m0`–`m3` at ordinals 0–3, under version
  `history:0:incarnation:…`.
- `02-after-newest-page`: the same request after the move. The same messages,
  at ordinals 1–4, under a new version.
- `03-after-claim-held-before`: a claim built from page 01, sent after the
  move. The reader answers `cursor_expired`, with the whole newest page in
  `resync` under the new version.

So a chat the app holds from before the move, as a saved chat does, must take
the new page whole rather than merge it by ordinal.

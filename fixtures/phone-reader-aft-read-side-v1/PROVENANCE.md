# Provenance

From Chat Views (Occipital), tag `phone-reader-aft-read-side-v1` at commit
`6086d5f2` on its main. Its README, its manifest and the 42 request and reply
files are copied byte for byte. Chat Views served the replies from AFT's
recording at AFT main `f1e74a286a`; the producer's README describes how the
calls were recorded.

- SHA-256 of `SHA256SUMS`: `e295c556f9a8436065bd13e217cb6b7b42b5a023d9f341a7461b5866401ec9e2`
- SHA-256 of `README.md` (not listed in `SHA256SUMS`):
  `fc2bc618ba4cf0964cd03a0ef9b4a7da00d07e6e18b7ed49ea0bf093dfe699fd`

`shasum -a 256 -c SHA256SUMS` passed. `crates/core/tests/pin_checksums.rs`
checks both digests and verifies each request and reply against the manifest.

Desktop replays the recording in `src/dialog/call/tests/aft_read_side.rs`. The
transcript uses nine of the 13 served pins. The set includes a
`display.template` reply for each of the 18 distinct row and page digests. It
does not include exact transcript replies, so the replay doesn't supply full
tool results to the templates that can show output.

Desktop can evaluate both templates for every recorded call. Its chat shows
built-in row titles, and its normal View prefers the built-in tool adapter
over these provider pages. The replay checks what mounts normally and checks
what the page painter draws when it is given the evaluated provider page
directly, without changing that preference.

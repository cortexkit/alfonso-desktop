# Provenance

Chat Views (Occipital) tagged `phone-reader-aft-read-side-v2` at `fbbdba33`,
using the Code Tools recording from `a9787593`. The 42 requests and replies
match the checksums in that tag’s manifest.

- SHA-256 of `SHA256SUMS`: `e0f7cbff75af1946f4e8df6259834db630b255cdc47472fa56ebfe136e80c329`
- SHA-256 of `README.md`: `8797f3070b2ea2dd64e9f86465c63db5438359963b3bf8e1fd558079b6844b78`

Only `02-views.json` and `03-records.json` changed among the 42 requests and
replies. `src/chat/fold/words_tests/aft.rs` replays both revisions to check
that late replies cannot restore the old wording. The dialog tests keep the
first recording to cover older calls.

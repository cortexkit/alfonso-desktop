# Rich reply reader samples

These four replies come from a larger set and include `richUi`, the dialect and
catalog digest identifying which display-tag rules apply to a reply:

- `63-newest-page.json`: a newest transcript page; reply ordinal 99 carries `richUi`.
- `64-exact-read.json`: a full-content read of reply ordinal 99, also with `richUi`.
- `61-display-watch.notice-2.json` and `61-display-watch.notice-3.json`: display
  watch frames carrying the same metadata while the reply streams.

The replies' form was recorded from Chat Views. Every letter in the texts was replaced by `x` (capitals by `X`) in this repository, so the checksums are ours.

`SHA256SUMS` is this repository's manifest of every file in this folder except itself, including this README, and `crates/core/tests/pin_checksums.rs` pins it.

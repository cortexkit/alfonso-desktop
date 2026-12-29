# Recordings of `ck upgrade`

These are the recordings from `vectors/ck-upgrade-run-v1` in CortexKit's
`subconscious` repository at tag `ck-upgrade-run-v1-v1.7` (a lightweight tag on
commit `94352e0e6cdcb0d139fa250c90d54cd5ab5886e8`), copied byte for byte.

- 66 files from Subconscious: `README.md`, `SHA256SUMS`, 37 `.jsonl` streams and
  27 `.json` documents.
- `SHA256SUMS` lists the 64 sample and document files, not `README.md`. Its own
  SHA-256 is `c01aca23ad4bf52a33fdc1692390f5fdb8a9f73d1057379bd7c38a7f32e18262`
  and `README.md`'s is
  `3271a8b8b0f3a941ac44c91f1c12cfdef216debd4fe55d8cf4b8953aa20503de`.
  `crates/core/tests/pin_checksums.rs` verifies both.

Against v1.2, which this folder held before, v1.7 adds `in_place` on a plan
(`review-in-place.json`), `not_running` in an ended run's `upgrade`
(`updated-one-not-running.jsonl`), `settings_protection` in `end.upgrade`
(`updated-protection-on.jsonl`), `macos_too_old` refusals
(`refused-macos-too-old.jsonl`, `review-macos-too-old.json`), `put-back-and-updated.jsonl`
and `asks` on reviews (`review-asks.json`, and explicit `asks` on older review
samples). Its `needs_approval` recordings carry settings protection's name
("Settings protection is on…").

The wire contract is `docs/ck-json.md` at that commit, under `Updates` and
`ck.upgrade/v1`.

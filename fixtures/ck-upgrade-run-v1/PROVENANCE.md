# Recordings of `ck upgrade`

These are the recordings from `vectors/ck-upgrade-run-v1` in CortexKit's
`subconscious` repository at tag `ck-upgrade-run-v1-v1.9` (a lightweight tag on
commit `cf92fa7bcfc36896a5c6a8eee37bad4708baba9d`), copied byte for byte.

- 74 files from Subconscious: `README.md`, `SHA256SUMS`, 42 `.jsonl` streams and
  30 `.json` documents.
- `SHA256SUMS` lists the 72 sample and document files, not `README.md`. Its own
  SHA-256 is `9b6714c0835010b8b04edcc94cda05973fbaa922186cfe7aaafbc6bdf451e360`
  and `README.md`'s is
  `96c35856fa68efe9d25a3203d4755e53417ee54b78ffc3cea179fa7ee04e4c3a`.
  `crates/core/tests/pin_checksums.rs` verifies both.

Against v1.2, which this folder held before, v1.7 adds `in_place` on a plan
(`review-in-place.json`), `not_running` in an ended run's `upgrade`
(`updated-one-not-running.jsonl`), `settings_protection` in `end.upgrade`
(`updated-protection-on.jsonl`), `macos_too_old` refusals
(`refused-macos-too-old.jsonl`, `review-macos-too-old.json`), `put-back-and-updated.jsonl`
and `asks` on reviews (`review-asks.json`, and explicit `asks` on older review
samples). Its `needs_approval` recordings carry settings protection's name
("Settings protection is on…").

Version 1.9 adds stopped runs, stop refusals, service replacement outcomes,
stop permission, and structured causes on reasons and errors.

The wire contract is `docs/ck-json.md` at that commit, under `Updates` and
`ck.upgrade/v1`.

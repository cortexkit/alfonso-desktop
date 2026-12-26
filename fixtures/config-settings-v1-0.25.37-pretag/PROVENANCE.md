# Provenance

- Repository: `subconscious`
- Producer path: `vectors/config-settings-v1`
- Commit: `a1e285c7ca5f707e69f2dfd895969ba61d739f1f`,
  copied before the set had a tag. Replace it with the tagged set, in a
  directory of that name.
- For: settings from CortexKit service 0.25.37 on: a change that waits for approval
  after `config.apply` (`apply-waiting.json`), and what only a person may do
  (`unstamp-person-only.json`).

`fixtures/config-settings-v1/` stays beside it: that is what an older service sends.

Every file but this one is the producer's, byte for byte, checked against its
`SHA256SUMS`. That manifest leaves out `README.md`, whose digest is pinned in
`crates/core/tests/pin_checksums.rs`.

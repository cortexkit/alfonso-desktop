# Provenance

- Repository: `subconscious`
- Producer path: `vectors/config-settings-v1`
- Source: the `shared-ckdesk-readers/core-0.25.40-pretag` handoff, received on
  25 December 2026 before the set had a tag. The handoff names no commit, so
  none is recorded here. Replace it with the tagged set, in a directory of
  that name.
- For: CortexKit service 0.25.40 on. A plan for changed settings files leaves
  out the files of a part that doesn't run and says so in `waiting_modules`
  (`plan-waiting-module.json`, which still has other changes), or says
  `nothing_to_approve: true` when nothing outside those parts changed
  (`plan-nothing-to-approve.json`).

The handoff held `SHA256SUMS` and the two JSON files under
`config-settings-v1/`. All three are the producer's, byte for byte and never
edited; the two JSON files were checked against `SHA256SUMS`. `SHA256SUMS` is
pinned under `manifests` (which also checks the two files it lists) and this
file's digest is pinned under `archived` in
`crates/core/tests/pin_checksums.rs`. This file is the only one here not from
the producer.

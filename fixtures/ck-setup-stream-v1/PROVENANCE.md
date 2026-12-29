# Where these samples come from

Subconscious's recorded streams of `ck setup --stream` and
`ck setup --stream --choose` (`ck.setup.event/v1`), of
`ck setup operator-prompt --stream`, and of the first install's small
downloader, copied byte for byte.

- Repository: CortexKit's `subconscious`, folder `vectors/ck-setup-stream-v1/`
- Tag: `ck-setup-stream-v1-v1.13` (lightweight tag on the commit below)
- Commit: `94352e0e6cdcb0d139fa250c90d54cd5ab5886e8`
- 70 files from Subconscious: `README.md`, `SHA256SUMS` and the 68
  recordings. `SHA256SUMS` lists `README.md` and every `.jsonl` sample; its
  own SHA-256 is `36bfeca416725a0f5247301de07d0c7e85127f338139a0638e3c53df16fdfb2e`.
- The contract they follow is `docs/ck-json.md` in that repository at the tag,
  section "ck.setup.event/v1".

`README.md` is Subconscious's own and says what each sample shows. The samples
are stdout only: the answers the app would send are not part of the set.

This one tagged folder replaces the untagged copies that stood beside it in
`ck-setup-stream-v1-0.25.37-pretag` and `ck-setup-stream-v1-0.25.39-pretag`,
both now deleted. Against v1.7, which this folder held before, v1.13 adds
`macos-too-old` (macOS older than CortexKit supports, `retry: false`), the
`protection-*` endings (`settings_protection` in `summary`), the
`update-first*` streams (setup updates an older part before it starts), more
`operator-prompt-*` recordings (saved keys, Alfonso, bubblewrap packages, and
all three together), and the five standalone `operator-prompt-alone-*` runs.
`operator_prompt` questions mark `headings`, part texts name each step once,
and ordinary recordings were recorded on a newer build, so byte counts and
some sentences differ from v1.7.

`ck-setup-stream-v1.1` (tag `ck-setup-stream-v1-v1.1`) stays beside this folder
for an older installed `ck` that stays on a computer until it is updated.

To move to a later tag, copy the folder whole, check every file against
`SHA256SUMS`, and change the tag, the commit and the manifest's SHA-256 above.
This note is ours: it is not part of the set and no manifest lists it.

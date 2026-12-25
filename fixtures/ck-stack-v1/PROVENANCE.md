# Where these samples come from

Subconscious's recorded runs of `ck stack status --json`
(`ck.stack.status/v1`) and `ck stack start --json` (`ck.stack.result/v1`),
copied byte for byte. Subconscious is the project that makes `ck`.

- Repository: CortexKit's `subconscious`, folder `vectors/ck-stack-v1/`
- Tag: `ck-stack-v1-v1.2` (tag object `71c252e3d9b16d792cfa90cb42e52d5e728d468a`)
- Commit: `9a48e2df0b0358ed9bf2443429734fb8ecb2a26e`
- 16 files from Subconscious: `README.md`, `SHA256SUMS` and the 14 it lists:
  seven runs, each a `.json` file (the run's stdout) and an `.exit` file (its
  exit code). `SHA256SUMS` doesn't list `README.md`. The manifest's SHA-256 is
  `c5bec06b1e9a83db7ba5d17de9a91b7795d09691d609dbd2189a6f87ed1a92e9`.
- The contract they follow is `docs/ck-json.md` in that repository at the tag,
  sections "ck.stack.status/v1" and "ck.stack.result/v1".

`README.md` is Subconscious's own: it says what each run shows and which
values it normalized (the daemon's process id and start time in
`status-running`, a scratch folder in `start-refusal`'s message).

To move to a later tag, copy the folder whole, check every file against
`SHA256SUMS`, and change the tag, the tag object, the commit and the manifest's
SHA-256 above. This note is ours: it is not part of the set and no manifest
lists it.

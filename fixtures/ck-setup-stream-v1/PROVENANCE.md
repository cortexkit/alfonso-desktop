# Where these samples come from

Subconscious's recorded streams of `ck setup --stream` and
`ck setup --stream --choose` (`ck.setup.event/v1`), and of the first install's
small downloader, copied byte for byte.

- Repository: CortexKit's `subconscious`, folder `vectors/ck-setup-stream-v1/`
- Tag: `ck-setup-stream-v1-v1.7` (tag object `9252a2eeeef17f49b75c40227f1771248e650ca2`)
- Commit: `9a48e2df0b0358ed9bf2443429734fb8ecb2a26e`
- 50 files from Subconscious: `README.md`, `SHA256SUMS` and the 48
  recordings. `SHA256SUMS` lists `README.md` and every `.jsonl` sample; its
  own SHA-256 is `b7d7db898d2946040e2dd489785776795e803e0049c12c636b6e21198c6dca25`.
- The contract they follow is `docs/ck-json.md` in that repository at the tag,
  section "ck.setup.event/v1".

`README.md` is Subconscious's own and says what each sample shows. The samples
are stdout only: the answers the app would send are not part of the set.

Earlier copies stood in `ck-setup-stream-v1` (v1.1, now kept beside this folder
in `ck-setup-stream-v1.1`) and `ck-setup-stream-v1.4` (v1.4, no longer kept).
v1.4 added the first nine `bootstrap-*` errors and `first-install-app`, and gave
Agents and Projects its new name. Against v1.4, v1.5 to v1.7 add two more
`bootstrap-*` errors (`setup-running`, `setup-unavailable`),
`first-install-app-alfonso` (`first-install-app` stays as recorded from a `ck`
before 0.25.20), three `continued-*` recordings of a first install continued
halfway through, and five `operator-prompt-*` recordings (question kind
`operator_prompt`, part state `not_now`). Many sentences change the daemon's
part name to "CortexKit" or "CortexKit service", add a "CortexKit account"
part to plans and checklists, and `bootstrap-other-ck` can now be retried
(`retry: true`).

To move to a later tag, copy the folder whole, check every file against
`SHA256SUMS`, and change the tag, the tag object, the commit and the
manifest's SHA-256 above. This note is ours: it is not part of the set and no
manifest lists it.

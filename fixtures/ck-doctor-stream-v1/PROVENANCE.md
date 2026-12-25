# Where these samples come from

Subconscious's sample streams of `ck doctor` for an app (`ck.doctor.event/v1`,
`ck.doctor.from/v1`, `ck.doctor.issue_preview/v1`), copied byte for byte.

- Repository: CortexKit's `subconscious`, folder `vectors/ck-doctor-stream-v1/`
- Tag: `ck-doctor-stream-v1-v1.5` (tag object `f2b70e1f616c75324900154bbd5d732b1297ef47`)
- Commit: `9a48e2df0b0358ed9bf2443429734fb8ecb2a26e`
- 76 files. `SHA256SUMS` here is the set's own root manifest; its SHA-256 is
  `fc830b77cab30c74cfd305238bc9f23d20c059f08a97b4626ebe95c67261ea33`. Each mode's folder has a manifest of its own, which the root one lists.
- The contract they follow is `docs/ck-json.md` in that repository at the tag,
  section "ck.doctor.event/v1".

`README.md` and each folder's `README.md` are Subconscious's own and say what
each sample shows. One sample, `check/reader`, is written by hand to hold an
event type and a field no reader knows.

First copied at `ck-doctor-stream-v1`, then moved to later tags. Against `v1`,
one sample changed in `v1.1`: in `check/findings` a module finding's `evidence`
is the array a module sends, where `v1` held an object no module ever sent. In
`v1.2` (tag `ck-doctor-stream-v1-v1.2`), in `fix/approved` the check after a
refused fix lists `vault/second` again with its plan digest, and in
`fix/changed-plan` it lists `vault/first`, whose stale digest was skipped, as
`ck doctor --fix` itself does (before, the samples' check after was always
clean). In `v1.3`, `agent/question` also forwards the check after the
assistant's fix, with one warning left.

In `v1.4` `issue/` gained `preview-with-words` and three `preview-gh-*`
previews, and `preview` gained a `gh` member (GitHub CLI state: `missing`,
`signed_out`, `signed_in` with `login`, or `unknown`); the app's preview
decoder passes `gh` over. In `v1.5` the doctor's group title for the daemon
became "CortexKit service", its running summary "CortexKit service running",
and `check/daemon-down`'s sentence "The CortexKit service didn't answer.".

To move to a later tag, copy the folder whole, check every manifest, and change
the tag's name and the three ids above (the tag object, the commit and the root
manifest's SHA-256). This note is ours: it is not part of the set and no manifest
lists it.

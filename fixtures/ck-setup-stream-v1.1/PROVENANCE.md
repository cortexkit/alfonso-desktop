# Where these samples come from

Subconscious's recorded streams of `ck setup --stream` and
`ck setup --stream --choose` (`ck.setup.event/v1`), copied byte for byte.

- Repository: CortexKit's `subconscious`, folder `vectors/ck-setup-stream-v1/`
- Tag: `ck-setup-stream-v1-v1.1` (tag object `6f5f0b64b66893e5659d79a66e147c74089c461e`)
- Commit: `ea8ec57748fd2577c43d229bb712544220296620` on `master`
- 29 files from Subconscious: `README.md`, `SHA256SUMS` and the 27 samples.
  `SHA256SUMS` lists `README.md` and every sample; its own SHA-256 is
  `5971d99748dceaffe06974f6311fb2c43dbf410cc69530b6dd3c788ce3023593`.
- The contract they follow is `docs/ck-json.md` in that repository at the tag,
  section "ck.setup.event/v1".

Why this older set is kept beside `ck-setup-stream-v1` (now v1.7): the app
also runs `ck setup --stream` from an `ck` already installed on a computer,
and a `ck` from before v1.4 stays on people's computers until it is updated.
Tests replay these v1.1 recordings to check the app still reads what such an
older installed `ck` writes.

`README.md` is Subconscious's own and says what each sample shows. The samples
are stdout only: the answers the app would send are not part of the set.

The v1.1 tag adds the fourteen `choose-*` recordings and
`could-not-continue`. Three existing recordings change a sentence each:
the unsupported-arguments error in `bad-args`, the failed-part explanation
in `failed-part`, and the message-hub result in `full-install`.

First copied from `master` at commit `1e98ee371`, before Subconscious tagged
the set, and moved to v1.0 afterwards. The v1.0 tag (object
`3a6bdcc7255d800f8d034582fe6973e836aff552`, commit
`a1a68de7690cfd4e34bc2b0e652ffcd40d180fb7`) changed the following against that
first copy:

- Each `plan` row's `name` is the part's plain name ("Credential Vault",
  "Daemon"), and a new member `module_id` carries the module's id
  (`claustrum`; `subconscious` for the daemon; null when a part is no module).
  Before, the id stood in the name: "Credential Vault (claustrum)".
- In `full-install` and `search-unavailable`, the daemon's download is 48
  bytes larger and Credential Vault's 96, so the plan's total is too.
- In `full-install`, the safety question's way out reads "Keep current
  settings" where it read "Not now".
- `SHA256SUMS` now lists `README.md` too.

To move to a later tag, copy the folder whole, check every file against
`SHA256SUMS`, and change the tag, the tag object, the commit and the
manifest's SHA-256 above. This note is ours: it is not part of the set and no
manifest lists it.

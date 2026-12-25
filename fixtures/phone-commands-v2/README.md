# phone-commands-v2

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-commands-v2/` at the
annotated tag `phone-commands-v2` (tag object
`c49c2eb48456b3d0733d9e8fe6e8020122ebc89f`, commit
`fb3f865815b409cfdf48c0a3736316216a2d31de`). Every file matches the folder's
`SHA256SUMS`, whose own sha256 is
`26fa084ca5a24784aed09c8672490174e703e0a12649b8ff0b81f0c8564e464f`.
Occipital's own README is `OCCI-README.md`.

The same twelve desktop calls as `phone-commands-v1` (details, the command
list, previews and runs of Magic Context's flush and status), recorded again
against the Magic Context build whose preview version leaves out token
counts. With the old build, a new turn in a working chat changed the counts
and so the version, and a run under the version the person saw was refused
as stale. Other changes: the status preview's table column reads "Now", the
flush result no longer reports Magic Context's internal view number, and the
flush preview (`06-preview-flush.json`) can run. `phone-commands-v1` keeps
the phone's calls through Callosum and a flush preview that can't run because
every queued drop is still in recent work, which a flush keeps.

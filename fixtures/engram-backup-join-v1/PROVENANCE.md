# A second computer uses the account's backups

Backup and Restore's (engram's) recorded sample set for a computer that joins
the backups its account already has, copied byte for byte from the
`engram-backup-join-v1.2` tag of `cortexkit/engram`, commit `c513863e`, folder
`engram-module/contract-samples/engram-backup-join-v1/`, with the producer's own
`README.md`. The producer publishes no checksums with it, so `SHA256SUMS` is this
repository's own, made from that copy.

v1.2 adds `way-back.json` and `changed-keys.json`, and changes nothing in the
other two.

- `app.json` is what the app reads: the replies of `engram.backup_join`, those
  of the shared `engram.backup_enable_cancel`, and the `setup` of
  `backup.overview` in every state of joining. `computers` lists the paired
  computers that are in the backup. A sample without it has a list that isn't
  known, which is not an empty one.
- `way-back.json` is the same for a computer that was in the backup and fell out
  of it: `setup.state` is `removed` or `keys_lost`, and an attempt that ends
  without success goes back there with its `reason`. Those samples carry no
  `computers`: the list comes again a moment later. `when` is the producer's note
  and no part of a reply.
- `peers.json` and `changed-keys.json` are what two computers' engrams say to
  each other. The app never sends or reads those operations; the files are kept
  so the set stays whole.

Each scenario holds `method`, `frame` (`response` or `error`) and `reply`, the
whole wire body. The names, request keys and times are the producer's
placeholders, and the encrypted keys in the answers of `peers.json` are
stand-ins that open nothing.

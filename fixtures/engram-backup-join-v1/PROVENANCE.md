# A second computer uses the account's backups

Backup and Restore's (engram's) recorded sample set for a computer that joins
the backups its account already has, copied byte for byte from
`cortexkit/engram`, commit `d6262b3c296ec9a00e8fa183073bb075b7145668`,
on 26 December 2026 before its tag, folder
`engram-module/contract-samples/engram-backup-join-v1/`, with the producer's own
`README.md`. The producer publishes no checksums with it, so `SHA256SUMS` is this
repository's own, made from that copy. Only `way-back.json` changed since
the `engram-backup-join-v1.6` tag at `78e467b0`: it adds the overview of a
removed computer whose backup still waits for upload.

v1.6 adds the three overviews of a join that waits for the computer's proxy to
`app.json` and changes nothing else. v1.5 added `asked-too-often.json`. v1.4
added `account-gone.json` and `introduced-card.json`.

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
- `copied.json` is the same for a computer that shares its backup entry with
  another one after a copied disk or a restored copy (`setup.state` is `copied`).
  Its question asks on that computer itself (`waiting_for_person` with
  `onlyHere: true` and no `confirmByMs` or `waitingFor`), and `engram.backup_join`
  without `computer` gives it a backup of its own. `when` is no part of a reply.
- `account-gone.json` is the same for a computer whose account was deleted while
  another computer backs up in the new one. `introduced-card.json` is the
  approval card for a computer that another of the person's computers
  introduced, with the fact `Paired through`.
- `asked-too-often.json` is a computer that waits, because the one it asked takes
  no request before `retryAtMs`: three in the last hour weren't allowed there. It
  goes on by itself, and `engram.backup_enable_cancel` calls it off.
- `peers.json` and `changed-keys.json` are what two computers' engrams say to
  each other. The app never sends or reads those operations; the files are kept
  so the set stays whole.

Each scenario holds `method`, `frame` (`response` or `error`) and `reply`, the
whole wire body. The names, request keys and times are the producer's
placeholders, and the encrypted keys in the answers of `peers.json` are
stand-ins that open nothing.

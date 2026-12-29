# Backup and Restore app operations v5

`replies.json` is Backup and Restore's (engram's) recorded sample set for the
operations the app's Backup & Restore place calls, copied byte for byte on
26 December 2026 before its tag from `cortexkit/engram`, commit
`d6262b3c296ec9a00e8fa183073bb075b7145668`, file
`engram-module/contract-samples/engram-backup-app-v5/replies.json`.
`SHA256SUMS` is the producer's own, from the same set. Its SHA-256 is
`221f67c26a5332c511ef31b61aa01e52fd2a0d3ac2f86c1fce4b9925e2389649`.

This set adds six samples of removed computers, their last copies, an old
entry and removal. It adds `manifestId` to restore points and `entry` and
`manifestId` to a browse restore recipe. The three samples from commit
`d82e1a40` previously kept in `engram-backup-app-v5-removed-computer-pretag`
are unchanged.

v10 adds three samples and changes none. A computer was removed from the
backup, but the backup keys haven't changed since. The overview says so with the
code `key_change_owed`, once when that ends by itself (`overview-key-change-owed`)
and once when a person has to remove the computer again
(`overview-key-change-needs-person`). Only then `computers-key-change-needs-person`
has a row for it, with `removed` and `keyChangeOwed`, and `engram.revoke` with its
id finishes the removal. The set records no frame of that operation; engram's
`SCHEMAS.stage2.md` at the same commit gives its refusals.

v9 adds seven samples and changes none:

- `restore-points-removed-computer` and `delete-preview-removed-computer`: a
  computer that was removed from the account still has a restore point, which
  can be deleted. `removesLast: true` says that nothing of that computer stays
  in the cloud afterwards; it is left out everywhere else.
- `overview-paused-upload-ending` and `overview-paused-upload-waits`: a pause
  stops the upload that runs. `progress` stands beside `paused` until it has
  stopped.
- `history-upload-paused`: the row of that upload. It is no failure.
- `restore-status-damaged-database`: a database that was damaged when it was
  backed up is restored as it is, and `damaged` names it, beside the finished
  result and inside it.
- `restore-private-damaged-database`: the same as a refusal of `restore.run`,
  which modules call for themselves. The app has no operation for it.

v8 changes only sentences of the samples that v7 added: modules and
projects go by the names people see.

v7 adds nine samples and changes none. Two are history rows: a backup skipped
because the disk was full (`not_enough_disk_space`), and an upload that
stepped aside (`upload_stepped_aside`). Seven are overviews in the state
`failing`: the full disk, and six in which only a module or a project was
left out, all with the code `backup_health_degraded`. The producer's
`engram-module/src/health/mod.rs` picks that code only when nothing keeps
the rest from being backed up.

Two samples changed at v6: `computers` and `computers-with-names`.
Their rows carry `machine`, the computer's fleet identifier or null. It is
distinct from `computer`, the identifier in the backup account.

v5 replaces the v3 set this app pinned before: every v3 scenario is here,
and all but four answer the same bytes. Those four (`overview`,
`overview-watch`, `usage` and `quota-below-used`) differ only in the
recorded sizes, and in the overview's recovery member described below. The
place reads the computers, restore points, a folder's files, deletions,
the storage limit and the overview from this set.

What v4 and v5 added:

- **`recoveryKey`** on `backup.overview` and its watch, replacing
  `recoveryCode`. `{set: true, id}` when the account's recovery copy is
  sealed with the vault's recovery key, whose 24 words then recover the
  backups; `{set: false, id: null}` while it is still sealed with the old
  Backup and Restore code, and on a computer that backs up only to itself
  (`overview-local-only`). engram leaves the member out when it can't
  vouch for the copy it has cached.
- **`recoveryMove`** on the overview of a cloud account whose copy is still
  sealed with the old code: `{state, waitingFor}`, where `state` is `ready`
  (`overview-recovery-move-ready`), `waiting` (another computer must update
  first; `waitingFor` names each one, or holds `null` for a computer whose
  name can't be read) or `declined` (the person cancelled this computer's
  check). It is absent until the vault holds a recovery key, and after the
  move.
- **`engram.recovery_move`**, the move itself. It takes no request key: it
  asks this computer's check, and an account another computer already
  moved answers `{moved: true}` without asking. The set records no frame
  of it; engram's `SCHEMAS.stage2.md` and
  `engram-module/src/enrollment/recovery_move.rs` at the same commit give
  its refusals (`readers_not_ready`, `operator_declined`,
  `recovery_move_in_progress`, `recovery_move_conflict`,
  `recovery_key_missing` and others).
- **`credit`** and the state **`out_of_credit`**: a prepaid account that
  ran out of credit stops backing up, and engram's sentence says when the
  cloud deletes its backups (`overview-out-of-credit`), that it already
  did (`overview-deleted-for-credit`), or that the account never had credit
  (`overview-never-funded`). `overview-not-billed` is an account that is
  not billed. `credit` is `{mode, state, sinceMs, deleteAfterMs,
  deletedForCreditAtMs?, neverFunded?}`.
- **`backup.run`** refused with `credit_exhausted` (`enable-out-of-credit`,
  `enable-never-funded`). That is turning cloud backup on, which this app
  has no operation for.

The file holds `contract` (the set's name) and `samples`, a map from a
scenario name to one recorded frame: `method` names the operation, `frame`
is `response`, `error` or a watch event, and `reply` is the complete wire
body, either the `result` envelope or the route error. The requests are not
recorded, except that some scenarios keep theirs in `request`;
engram's `SCHEMAS.stage2.md` at the same commit gives each operation's
parameters.

Times are fixed placeholders around 1800000000000 ms, and job ids are
zero-padded counters, so a sample says nothing about a real account.

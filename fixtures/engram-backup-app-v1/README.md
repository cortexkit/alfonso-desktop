# Backup and Restore app operations v1

`replies.json` is Backup and Restore's (engram's) recorded sample set for the
operations the app's Backup & Restore place calls, copied byte for byte from
engram tag `engram-backup-app-v1`, file
`engram-module/contract-samples/engram-backup-app-v1/replies.json`.
`SHA256SUMS` is engram's own, from tag `engram-backup-app-v1.1`,
which added it; `replies.json` is byte-identical at both tags.

The file holds `contract` (the set's name) and `samples`, a map from a
scenario name to one recorded frame: `method` names the operation, `frame` is
`response` or a watch event, and `reply` is the complete wire body, either the
`result` envelope or the route error. The requests are not recorded; engram's
`SCHEMAS.stage2.md` at the same tag, section "Backup app
(`engram-backup-app-v1`)", gives each operation's parameters.

Times are fixed placeholders around 1800000000000 ms, and job ids are
zero-padded counters, so a sample says nothing about a real account.

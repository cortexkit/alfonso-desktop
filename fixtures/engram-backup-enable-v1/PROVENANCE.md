# Turning on backup

Backup and Restore's (engram's) recorded sample set for turning on backup for a
computer, copied byte for byte from the `engram-backup-enable-v1.3` tag of
`cortexkit/engram`, commit `c513863e`, folder
`engram-module/contract-samples/engram-backup-enable-v1/`, with the producer's
own `README.md`. The producer publishes no checksums with it, so `SHA256SUMS` is
this repository's own, made from that copy.

v1.3 adds `way-back.json` and changes nothing in `replies.json`. The new file
says what `engram.backup_enable` answers on a computer that was in the backup and
fell out of it. `when` in a sample is the producer's note and no part of a reply.

`replies.json` holds the replies of `engram.backup_enable` and
`engram.backup_enable_cancel`, and the member `setup` that `backup.overview`
and `backup.overview_watch` carry. `replies` maps a scenario to one recorded
frame: `method` names the operation, `frame` is `response`, `error` or
`stream_data`, and `reply` is the whole wire body. A `response` wraps its value
in `{"result": …}`, a `stream_data` body is the value itself, and a refusal
that brings the current setup carries it in `detail.setup`.

- `checking` stands beside the state `off` while the account hasn't answered yet
  whether it has backups (`overview_checking`, new in v1.2).
- `offer` is there only when the prices are known (`overview_offer`). Its
  amounts are decimal strings, in billionths of the currency.
- `requestKey` and `quotaBytes` belong to the running setup or to the last one.

Names, request keys and times are the producer's placeholders.

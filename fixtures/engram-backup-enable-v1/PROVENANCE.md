# Turning on backup

Backup and Restore's (engram's) recorded sample set for turning on backup for a
computer, copied byte for byte from the `engram-backup-enable-v1.5` tag of
`cortexkit/engram`, commit `c6602bc7`, folder
`engram-module/contract-samples/engram-backup-enable-v1/`, with the producer's
own `README.md`. The producer publishes no checksums with it, so `SHA256SUMS` is
this repository's own, made from that copy.

`way-back.json` says what `engram.backup_enable` answers on a computer that was
in the backup and fell out of it. `account-gone.json` (new in v1.4) is a computer
whose account was deleted: the overview fails with the code `account_gone` and
its `setup` offers what a new computer is offered. `when` in a sample is the
producer's note and no part of a reply.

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
- `failed_cloud_proxy_unreachable`, `failed_cloud_proxy_refused` and
  `failed_cloud_proxy_sign_in` (new in v1.5) take the place of
  `failed_cloud_unavailable` where the proxy set on the computer stands in the way.
- `requestKey` and `quotaBytes` belong to the running setup or to the last one.

Names, request keys and times are the producer's placeholders.

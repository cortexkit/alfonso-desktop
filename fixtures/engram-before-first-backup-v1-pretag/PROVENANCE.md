# A computer that isn't in a backup yet

`before-the-first-backup.json` is Backup and Restore's (engram's) recording of
what the page Backup & Restore reads on a computer whose account is invited and
never had a backup, copied byte for byte before a tag. It becomes a file of
`engram-backup-enable-v1` with Backup and Restore 0.1.10, and this folder goes
then. `SHA256SUMS` is this repository's own.

`backup.list` is refused with `not_enrolled` there, which means that there are no
backups yet: the page has to offer the first one. Any other refusal of it says
nothing about that.

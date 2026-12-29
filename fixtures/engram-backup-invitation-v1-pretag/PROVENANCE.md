# Whether an account is invited to cloud backup

`invitation.json` is Backup and Restore's (engram's) recorded set for
`setup.invitation`, copied byte for byte from its private revision `4781ec0b`
before a tag. It becomes a file of `engram-backup-enable-v1` with the next tag,
and this folder goes then. `SHA256SUMS` is this repository's own.

The member says what the account service answered: `invited`, `not_invited` or
`unknown`. An account that has backups already carries none. A fresh read checks
access before credit, so an account that is out of credit is `invited`; a credit
error by itself proves nothing.

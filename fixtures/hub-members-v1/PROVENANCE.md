# Hub members

Copied unchanged from `cortexkit/entorhinal`, `test-vectors/hub-members-v1/`,
at tag `hub-members-v1` (commit `3d1346ac476bce6563dec621545190455f61684e`).
The SHA-256 of `SHA256SUMS` is
`eaabf5a0182559a8a7956505dc31c9ded8021db9a69461582851d0e2b355558d`. It covers
`current.json`, `sharing-disabled.json` and `stale.json`. The fixture test
also checks the SHA-256 of the producer's README, which its manifest does not
list.

The app reads only each member's id and its `on_roster` and `removed` flags,
with the hub's id, `verified_through`, `stale` and `this_machine_id`. The
members' keys are skipped unread.

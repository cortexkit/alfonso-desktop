# The vault's change sets for synced names

Copied unchanged from claustrum's `sync-change-sets-v1` samples, recorded by
the vault's own handlers at commit `9678ef40`. In `module-cookie.json` the vault
later gave the cookie an invented name; nothing else changed. Every sample matches its entry
in the producer's `SHA256SUMS`, copied unchanged here, whose SHA-256 is
`a95067c016e04fb907863c415f4dfe3e58d43cdfa234c1620f76c0e243535f55`.

A synced name's listing carries the `{item_id, version}` pairs of the value
the person sees (`sync.items`). A change the person makes to it (removing a
key, replacing a key, deleting a secret) carries exactly that set, and the
vault refuses it without writing when the set no longer matches what it
holds: an item added, a version raised, a set left out, or a name whose
values differ (`sync_conflict_unresolved`).

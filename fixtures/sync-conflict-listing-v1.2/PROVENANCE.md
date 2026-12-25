# The vault's synced-name conflict listings

Copied unchanged from claustrum's `sync-conflict-listing-v1.2` samples, recorded
by the vault's own handlers at commit `9678ef40`. `cases.json` matches its entry
in the producer's `SHA256SUMS`, copied unchanged here, whose SHA-256 is
`a6f36b80aca22de83025f5ecea808154688027b6deb71cfa023c042ff64dba4e`.
`README.md` is the producer's, unchanged and not listed in its manifest.

When two computers save different values under one synced name, the vault's
listings (`secret.list` and `connectors.list`) carry the name once, with a
`sync_conflict` holding every candidate version: its item id, version, owner
computer, creation time and whether this vault serves it (`in_use`). The
person keeps one with `sync.resolve`, which names the exact candidate set the
choice was made over; a set that changed since it was listed is refused.

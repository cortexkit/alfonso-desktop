# A plugin whose sign-in lacks its permissions

Samples from Service Connections (Plexus), copied byte for byte at the tag
`connections-missing-scopes-v1` (commit `91cf3a15`). Every file was checked
against the producer's `SHA256SUMS`; that file's SHA-256 digest is
`432116615b912c73c9cf819395fb63133d9a2db1b780dd7bb4d04e3f21bf4a70`, which the
desktop's `pin_checksums` test pins.

The app replays `overview.json` and `watch-permission-added.json`: what a
plugin's row and page say of the permissions its saved sign-in lacks, what Add
permission asks for, and that both go once the permissions are there. The two
refusals are a Fonso's, which the app doesn't read.

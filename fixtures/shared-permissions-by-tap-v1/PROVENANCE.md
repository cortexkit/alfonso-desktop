# Provenance

- Repository: `cortexkit/plexus`
- Tag: `shared-permissions-by-tap-v1` (commit `ad8715dc58325ca7f210df974c1af09fc1f11679`)
- For: an everyday permission that counts on all computers and needs only a tap. Names, keys
and addresses are made up. The app reads the `switch-*.json` files and the two lists of
permissions; the two `permissions-record-*.json` files are kept so that the set is whole.

Every file but this one is the producer's, byte for byte. `SHA256SUMS` is the producer's
manifest, and `crates/core/tests/pin_checksums.rs` pins it.

# Shared settings, signed once more with a new approval key

`fleet-renew.json` is what CortexKit's daemon (Subconscious) answers to
`config.fleet_renew`: the shared settings that a key signed that is gone, as
unsigned records for the key registered now. It was copied byte for byte on
25 December 2026 from the daemon's `config-settings-v1` samples, before their
tag; a core after 0.25.39 is the first that knows the call. The names, keys and
values are made up, and the record ids and times are fixed, where the daemon
draws a new id at each call.

- `request` and `reply`: the first page. `next` says where the second starts. A
  real page holds up to 64 records; this one was cut after one.
- `next_request` and `next_reply`: the second and last page.
- `empty_request` and `empty_reply`: a key that signed nothing here.

`crates/core/tests/pin_checksums.rs` pins the digest of `SHA256SUMS`, which
covers the sample.

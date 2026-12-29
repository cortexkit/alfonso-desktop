# Provenance

What the account's program prints while it connects GitHub, and when it is
asked for the connection or ends it, recorded by its makers and handed over
before its tag, on 24 December 2026 and with its version 1.1 on 26 December.
Version 1.1 wrote `status-shared.json`, `status-standing-by.json` and
`disconnected.json` by hand, until its program is built. Every file is the
producer's, byte for byte, and `SHA256SUMS` lists each, the README too. All
names, numbers and addresses in them are made up.

- Repository: `cortexkit/cortexkit-account`, the program `ck-account`
- Tag: none yet (`relay-connect-json-v1.1`)
- SHA-256 of `SHA256SUMS`: `d99d943c629a0a5b947631a1feb40849038789fc1b7faca7c165cf8703665986`

Read by the tests of `crates/wire/src/github_relay.rs`, of the connection's
rules in `crates/catalog/src/sign_ins/connect_github/run.rs`, and of the run
itself in `src/source/connect_github.rs`.

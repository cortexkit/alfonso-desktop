# Provenance

Credential Vault (`claustrum`), its samples of a sign-in that moves from one of
the person's computers to another, for the capability `login-move/v1`. Copied
byte for byte on 26 December 2026, before their tag, from the folder the
vault's owner shared. In the vault's own repository they are
`crates/credentials-module/tests/vectors/login-move-v1/`.

The SHA-256 of `SHA256SUMS` is
`1cab8baea2325bf029badc863f34644efd788ee481bfde810a9dc13b8d752d6b`.

This app makes the calls under `operator_op` and reads the row under
`connectors_list_row`; the other members are between the vaults of two
computers. `pin_checksums` verifies the manifest and both files it lists. The
readers' tests are in `crates/wire/src/wire/connectors/moving/tests.rs`, those
of the rules and words in `crates/catalog/src/sign_ins/moving/tests.rs`.

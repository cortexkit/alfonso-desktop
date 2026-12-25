# Source

Samples from the vault's credentials module (`ck-claustrum`,
`credentials-module`): its desktop sign-in handlers (`login.start`,
`login.watch`, `login.complete`) for Gemini CLI (`oauth:google`) and
Antigravity (`antigravity:google`), produced by its test
`google_desktop_wire_samples` (the command is in `README.md`).

Copied byte for byte from the vault's `login-google-v1` tag, at claustrum
master commit `3933b059`. Every file was checked against the producer's
`SHA256SUMS`; that file's SHA-256 digest is
`3ebf45bfbb4a09c301b8184396bdf4aa702ecd3d69bae1ff1181fa387d70e575`, which the
desktop's `pin_checksums` test pins.

Read by the Add dialog's tests of Google's browser sign-ins
(`src/panes/sign_ins/tests/add/google.rs`): both catalog rows, a first
sign-in's start and watch, a pasted callback's `login.complete`, a busy
sign-in port, Sign in again on a held Antigravity row, and a second
Antigravity account under a name of its own. Core's tests of a second
account (`crates/catalog/src/sign_ins/state/tests/second_account.rs`) read it
too.

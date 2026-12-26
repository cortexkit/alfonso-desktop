# The projects of an old Magic Context 0.49 store that still have memories or notes

Magic Context's own recordings, at the tag `mc-import-projects-v2`
(`ea9c73cd45909aaf70cf868f65023c189b55fd36`).
`SHA256SUMS`, the request, the replies, one import by project and `README.md` are the
producer's, byte for byte.

- sha256 of `SHA256SUMS`: `254d30ef75a8148d19abc87e9543d1ee2221b22f88d4839a698c1cd6ee9e1efb`
- sha256 of the producer's `README.md`, which `SHA256SUMS` doesn't list:
  `3b5fedf3af28faf75cb0f2525dc39e2e26e3dd62ed5842f2ec605dc49724ebaf`

Read by `crates/wire/src/wire/mc_import/projects/tests.rs`, and by the import
sheet's tests of the numbers beside each project
(`crates/core/src/panes/import049/tests/counts_tests.rs`). The app never sends
the import by project itself; Agent Coordination does.

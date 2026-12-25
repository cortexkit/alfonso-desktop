# Source

Replies of the CortexKit account service, whose repository is private; its tag
is `account-deletion-vectors-v1`.

- sha256 of `SHA256SUMS`:
  `611708dd772a619a12fa6296e204181c1d5211706c7d1c9045f74a4adfb6cb03`

The four JSON files are copied byte for byte from that tag and were checked
against the `SHA256SUMS` beside them. `README.md` is a short note of ours.
The tagged directory also holds `record-samples.ts`, the service's recording
script; it is not a sample and is not copied.

The desktop reads `account.json`'s sign-in, request, read and cancel replies and
`rendezvous.json`'s device read and cancel replies; the computer, catalog and
build-server cases belong to other clients and are listed as such by the test
that decodes every case (`crates/fed/src/deletion/tests.rs`).

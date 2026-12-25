# Source

Repository: cortexkit/cingulate (Approvals), folder `test-vectors/permissions-v1/`.

- Tag: `permissions-project-holder-v1` (tag object
  `0f22b2eca5318774a4e90b1b940125bc87050bc8`) at commit `a4e8c0afb4c71802fea4e11840d330af394eb92b`
- sha256 of `SHA256SUMS`: `d158f2fbfb7217f9b4b4119402492d875f4248147b6e79700c667cb35d99c24e`

Every file except this note is copied byte for byte from that tag.
`shasum -a 256 -c SHA256SUMS` passes for all 145 files it lists, `README.md`
included: it is Approvals' own note on every case.

The set replaces the one from tag `permissions-revoke-pending-v1` (commit
`245c594da756`), whose samples this app already
read; they are unchanged here. Over it, Approvals holds one grant by the
project folder, which carries no agent id and appears only in unfiltered
lists:

- `provider-list-project-holder.json`: an AFT `programs` grant for two
  programs, held by the project folder. Card `el_9` minted it; the row has
  no agent id or expiry.
- `provider-list-project-holder-agent-filtered.json`: the same AFT list
  filtered to `agent-alf` holds no rows; the project grant is not held by
  that agent.
- `served-list-all-project-holder.json`: a `permissions.list_all` reply
  relaying AFT's project-held grant unchanged, with the project root and
  the provider's label.

Read by the Permissions pane (`crates/wire/src/wire/permissions.rs`). Each
case holds a request and its reply without the `{"result": …}` around it on
the wire. The `.jcs` and `.sha256` files are the producer's pinned encodings
of the same cases; this app reads only the `.json` files.

The other `fixtures/permissions-*` folders hold copies of single files from
this folder, from earlier tags; each is byte for byte the same file as here.

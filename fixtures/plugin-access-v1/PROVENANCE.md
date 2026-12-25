# Source

Repository: CortexKit/plexus (Service Connections),
`crates/plexus-module/tests/fixtures/plugin-access-v1/`.

- Tag: `plugin-access-v1.6` (`c30c53bd527f992215c6b08f0d54ddeb141601f1`)
- Commit: `23055ecf8b47c813cf6c26cb0e15de5f6ca3916b`
- sha256 of `SHA256SUMS`: `d74b11bfc862a3df15d2270c1eca8b0df6eb06e8c06dfd10148dcb49b38785a5`

Every file in this directory except this note is copied byte for byte from
that tag. The checksum test verifies the published manifest and all 26 files
it lists, including examples for other consumers.

What they show, by Service Connections' own README at that tag:

- `list.json`: `plugin_access.list {agent_id}` answers every plugin installed
  on the computer that answers, with the Fonso's access to each (`none` or `granted`):
  none installed, two installed with one granted, a revoke of that grant, and
  the refusal of a list that names a package.
- `list-two-grants.json`: two grants for the same plugin share one Permissions
  row. Removing that permission leaves the plugin installed, with access off.
- `list-partial-grant.json`: a time-limited grant has a Permissions row even
  though the switch is off. Only `state` says whether the plugin is on.
- `revoke-confirmation-refusals.json`: removal was not confirmed. These
  replies match the grant confirmation refusals byte for byte.
- `paired-grant.json` and `paired-revoke.json`: the requests and replies for
  a switch confirmed on a paired desktop.
- `switch.json`: the replies to `plugin_access.grant`, `plugin_access.get`
  and `plugin_access.revoke`, and a version 1 `plugin_access_changed` event
  with its filter headers.
- `switch-*.json`: the refusals of a switch, and the administrator's revoke:
  - `switch-admission.json`: requests Service Connections doesn't admit, an
    unknown Fonso, and a fleet it couldn't read.
  - `switch-confirmation-refusals.json`: this computer's check declined,
    unavailable, or cut off when the caller's route closed.
  - `switch-install-refusals.json`: a package with no reviewed plugin
    install, and an install that changed while the check was open.
  - `switch-revoke-commit-failure.json`: a revoke the store couldn't write.
  - `switch-admin.json`: the administrator's revoke, which the app doesn't
    send.

Read by the Plugins section of a Fonso's configuration page
(`crates/wire/src/wire/plugin_access.rs`).

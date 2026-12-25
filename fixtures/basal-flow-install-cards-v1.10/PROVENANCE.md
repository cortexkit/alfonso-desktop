# Source

Repository: CortexKit/basal (Automations).

- Tag: `basal-flow-install-cards-v1.10` (a lightweight tag, so the tag ref is
  the commit itself)
- Commit: `b6bad26b098c72537fa9af06d2e9c49e598b66ab`
- sha256 of `SHA256SUMS`: `1143a6630e25192d8b3d5002ccdc131a7c686f92fc4d4690f368f45e577626f7`

`README.md`, `SHA256SUMS`, `agent.json`, `operator.json` and `local.json` are
copied byte for byte from `test-vectors/basal-flow-install-cards-v1.10/` at that
tag, and `shasum -a 256 -c SHA256SUMS` passed there and here. `README.md` is not
in `SHA256SUMS`; `crates/core/tests/pin_checksums.rs` pins `SHA256SUMS`, every
file `SHA256SUMS` lists, and `README.md`.

What they show: the `author` member of `flow_install` for each kind of author,
captured after a real `flow.install` as Basal's outbound `consent.request` call
to Cingulate (`provider`, `method`, `params`). `agent.json` has
`{"scope": "…", "agent_id": "…"}` for a verified Fonso whose scope and id the
daemon stamped on its route; `operator.json` has `{"operator": true}`;
`local.json` has `{"local": true}`.

The files are filing requests, not served desktop cards. Tests put
`params.flow_install.author` onto `flowInstall.author` of a served card
(`basal-flow-install-cards-served-v1.2` shows Cingulate serving `flowInstall`
and its inner snake_case members, `author` among them, unchanged). `agent_id`
is an opaque string used only to place and name a card for a Fonso the app's
fleet holds; it is never shown as text and decides nothing about an answer.

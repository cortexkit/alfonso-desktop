# Agent configuration v1

These samples come from Prefrontal's real management handlers with a trusted
desktop or a paired phone route. Each case lists the method and parameters,
followed by the wire reply. `watch_hint` records the initial and changed
StreamData bodies: apps read `agent.configuration` again after a hint.

The fixture uses a persona with mandatory, recommended and optional items.
It captures an untouched configuration, a batch of per-item changes and its
replay, a subsequent read, and a read while Basal's codemode tool provider is down.
`after_catalog_install` shows a flow enabled (`checked: true`) by a saved
per-agent generation. The skill from that generation is omitted because it
isn't served by the computer's current install set.
The fresh read includes a direct-only capability. The remaining cases cover
the configure refusals and a hire with an initial configuration, including a
refusal before identity creation and replay of a successful hire.

`plugins` records the installed plugin rows and their on/off states from Plexus.
`plugins_unavailable` shows an empty `plugins` list with `pluginsUnavailable`
when Plexus cannot be reached. A plugin revoke is sent to Plexus without
changing the configuration revision. The other plugin cases record the refusals
for enabling through Prefrontal, batching a plugin change, and a failed revoke.

`option_save` records an option and a capability saved together in one revision.
`after_option_save` shows the saved `reply_style` as `value` and the runner's
last accepted style as `applied`. The option's `values` include ids and titles,
not the tools that each value selects. `option_unknown_id` and
`option_unknown_value` show a mixed request refused without saving either change.

`agent.configuration` takes exactly one of `agentId` and `personaId`. Use
`personaId` before hiring an Alfonso. `persona_defaults` shows the built-in
`swe-head` manifest with a captured catalog from AFT, the repository tool provider,
and a fixture flow inventory,
without any agent or project-specific configuration. `default_head_configuration`
shows the same built-in groups on an agent read before any configuration is saved.
The preview contains the same persona and
item lists as an agent read, but omits agent ID, revision, update metadata,
persona update offer, pending plan state, and the per-option `applied` value.
Hire starts on the persona's option defaults and does not accept option changes.
It does not compose any configurable memory items, so the reply has no memory
rows. A persona preview does not have plugin rows, because those belong to an
individual agent.
`persona_not_found` and `catalog_persona_not_found` show that unknown built-in
and unserved catalog ids both return `persona_not_found` without `detail`.
`unready_hire_persona` shows the configured catalog id with `version: null`,
and `hire_in_progress` refuses to configure that Alfonso while fenced.
`agent.configuration_watch` still takes only `agentId`.

New moves use `prefrontal-agent/3`, which carries the saved configuration.
`SHA256SUMS` pins the generated `samples.json`.

From the repository root, regenerate with:

```sh
UPDATE_AGENT_CONFIGURATION_VECTORS="$PWD/test-vectors/agent-configuration-v1" cargo nextest run --locked -p prefrontal-core-module --bins -E 'test(=dispatch::agent_hire::samples::configuration::agent_configuration_app_samples_match_real_handlers)'
```

Run the same filtered test without the environment variable to check for drift.

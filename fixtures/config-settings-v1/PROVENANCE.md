# Configuration settings samples

- Repository: `subconscious`
- Producer path: `vectors/config-settings-v1`
- Tag: `config-settings-v1-v1.48`, commit `6051dd9cf1b39d5d3868bcf5eb5507a9817b84d7`.
  The 250 examples include plan and field authors, project approval cards,
  a service file change and the sequence of a waiting change by an agent.
- Earlier tag: `config-settings-v1-v1.44`, commit
  `94352e0e6cdcb0d139fa250c90d54cd5ab5886e8`. From v1.36 to v1.44 the set gains
  `apply-waiting.json`, `apply-unstamped.json` and `unstamp-person-only.json`,
  `plan-program.*` (`config.plan_program`), `plan-edit-ordinary.json` and
  `plan-field-texts.json` (`field_directions` and `field_texts` on the plan
  view), `plan-waiting-module.json` and `plan-nothing-to-approve.json`
  (`waiting_modules` and `nothing_to_approve`, also handed over earlier in
  `core-0.25.40-pretag`), `fleet-renew.json` (`config.fleet_renew`),
  `consent-request-field-texts.json`, and `project-get-left-out.json`,
  `project-show-left-out.json` and `project-status-left-out.json`. The daemon's
  schema gains `/proxy` and `/question_details` beside its six safety-marked
  settings, so its `schema_digest` and the `modules` and `watch` samples that
  carry it change, and `fleet-bound-k-local-raise-plan.json` moves to base
  revision 13. That version had 234 JSON samples. Our `.gitattributes` stays
  beside the set.

  Earlier tag notes, kept as written:

  v1.36 added what an update of a module brought while settings approval is on:
  `notes` in `config.show` (`show-update.*`), `setting_notes` in `config.status`
  (`status-update.reply.json`) and in a generation of `config.history`
  (`history-update.generation.json`). The 213 JSON samples of v1.35 were unchanged.
  In v1.35 (`9a48e2df0b0358ed9bf2443429734fb8ecb2a26e`) the
  daemon's settings display name is "CortexKit service", the safety
  lines and description for screen-reader actions say "the Alfonso app on
  this computer", and its schema digest and status warning text changed
  with them. All 213 JSON samples stay; v1.34's `level_before` and v1.33's
  `project_ref` map are unchanged. In v1.33
  (`d95c06cca`), the display-hints
  schema adds a `project_ref` map for personal maintenance choices keyed by
  project ID. The other 212 JSON samples are unchanged from v1.32.
  In v1.32 (`e9cf1da04`), the display-hints schema added an integer idle
  timeout in milliseconds. That set also added
  a schedule schema, refusal examples for schedules and units, and a request
  to review a shared value. Several replies carry updated display text.
  In v1.30 (`552c4f92de59097d8b58b7c9055462443844a188`), shared setting records
  name `subc` as the issuer. The `fleet-bound-*` examples distinguish
  local edits from changes to the shared limit. Tag v1.27 added separate daily
  and monthly limits. Two examples show how a computer can replace the
  shared list of project budgets with an empty list or a local copy of
  the same budgets. The previous tag, v1.26, includes the inherited
  settings read through `fleet`, record digests, seven local override
  examples and the server access schema. It includes a shared settings
  group, a plan for a shared value and its status, and separate delivery
  examples for Connected Devices. Desktop does not deliver those records.
  The set also covers problems with project settings and plans that edit
  a whole JSON value.
  In v1.21, the `pending-*` examples
  distinguish a change made in a settings file from an edit proposed by a
  client. Only the former appears as `pending_plan`, even when both wait.
  The producer recorded these on Unix. The desktop treats the file identities
  as data and never needs the sample paths to exist.
  Tag `config-settings-v1-v1.20` added project-layer set
  and remove plans for `/limit` in project A and the `x-ck-inherits` schema
  examples and refusals. Since v1.17, tags v1.18 and
  v1.19 added the safety question (`safety-question.*`, with the default
  level and the protections that hold at every level, `default` and
  `never_changes`, in `safety-question-defaults.reply.json`), its answer
  marker (`safety-asked.*`), which way each safety level moves each marked
  setting (`direction`: `tightens`, `loosens`, `same` or `unknown`, in
  `safety-levels-directions.reply.json`), a plan whose changed fields each
  say their direction (`plan-edit-field-directions.json`) and a tightening
  plan that adds a map entry (`plan-edit-tightening-map-entry.json`). The
  daemon's schema now sets Balanced's routine actions to ask only outside
  the Alfonso app and undoing an update to not ask by default, so its schema
  digest, the level plans (`plan-level-*.json`, which now also set
  `/confirm_update_undo`) and `safety-levels.reply.json` (now matching
  Balanced) changed with it. Tag `config-settings-v1-v1.17` (commit
  `a44359530`, daemon 0.59.2) gave the daemon's five settings titles, and its
  three string settings titled values (`oneOf`). Tag `config-settings-v1-v1.16` (tag object
  `bca5fcf4886d562cc9aa65856396af344ac0ae1c`, daemon 0.59.0) added the
  built-in Daemon row, its safety annotations (`schema-safety-marks.*`),
  safety level reads (`safety-levels.*`) and level plans (`plan-level-*.json`).
  The plan in `settings-card-open.json`, which the daemon stamps with a
  digest so an approval covers exactly that plan, now also binds the
  daemon's own settings file, so its digest changed. Tag v1.15 added `provided_by` to unmet dependencies, and
  v1.14 added the `x-ck-needs-fleet` schema hint.
  Tag v1.13 (tag object
  `8bb63efd47497626840e3d6f6de97abfd06191f5`, commit
  `a186388be5fb7231d2b9fea20ada2347b94fceae`, subc-config 0.1.23), which adds
  dependency hints (`x-ck-requires`, `x-ck-shown-when`, `x-ck-platforms`,
  `x-ck-hidden`, and the daemon's `dependencies` list:
  `schema-dependencies.*`, `show-dependencies.*`,
  `show-dependencies-satisfied.*`) and a plan that only tightens a rule
  (`plan-edit-tightening-only.json`, `plan-get-tightening-only.json`).
  Tag v1.12 before it (a lightweight tag on commit
  `3f2dc8f0286809a23a1aa1283fc48b0a5ad85703`, subc-config 0.1.21) added
  technical levels (`x-ck-level`: `schema-setting-levels.{request,reply}.json`),
  titled values for a closed string setting (`schema-titled-values.{request,reply}.json`,
  `plan-edit-titled-values.json`, `plan-refused-titled-values.json`) and the
  per-key sources of a merged map setting (`show-map-keys.{request,reply}.json`).
  Tag v1.11 before it (tag object
  `b7391ad6e6d97c371d66b4530e8ab8755614ff47`, commit `6a5d771847bc5d01b341f0d28aa0a2ed4e81f20b`) added
  the display hints `x-ck-table`, `x-ck-key-kind`, `x-ck-path` and
  `x-ck-ordered` (`schema-display-hints.{request,reply}.json`) and each
  module's `icon`. Tag v1.10 before it (tag object
  `2116be7f857dac2684c3e5fa2d6fe2fb43d82c9b`) added a JSON `pointer` to
  per-setting file errors in `project-status-file-errors.json`,
  `project-status-workspace-file-error.json`, and `project-watch.change.json`.
  Tag v1.9 before it (`de84a8e6d024551619fcc1570a4fe44da0725799`, commit
  `5d4b3e2e2d59145071d23e1e5d03a34ec6cac0e8`) added a plan whose one change
  is read only by new sessions (`plan-edit-new-sessions.json`) and the schema
  that declares it (`schema-new-sessions.{request,reply}.json`).
  Tag v1.8 before it added `unstamped` to each plan view, including views of
  file changes that have no `edit_plan`.
  Tag v1.7 before it added five samples about a change that waits because
  someone edited a settings file: `settings-card-open.json` (`config.status`
  naming the open approval card by its plan digest, with that plan's view),
  `workspace-settings-card.json` (a projection for one workspace file that two
  projects inherit), and three `config.revert` replies (`revert-success.json`,
  `revert-changed.json`, `revert-unknown.json`). Tag v1.6 before it added
  `schema-empty.reply.json`, the schema of a declared module with no settings
  (`properties: {}`). It also changes five older samples: a refused edit's
  message now says what is wrong with the value (`plan-refused.json`), the
  review of a project edit lists the settings it changes
  (`project-plan-edit.json`, and with it the plan digest that
  `project-apply-unstamped.json` names), and a module's own unreadable
  settings file is named by `path` (`show.file-error.reply.json`,
  `watch.file-error.json`).
  Tag v1.5 before it added a source for an
  empty table in `config.show`: the two `show-empty-objects` samples, and a
  table of named values (`projects`) in the flexible schema sample. Tag v1.4
  before it added where a project's refused settings file is: `layer`
  (`project` or `workspace`) and `path` on a project row's `file_error`, in
  the project watch samples and in two `config.status` samples. Tag v1.3
  added project settings: project rows on a watch that opts in with
  `projects: true`, project and workspace show, plan and apply samples.
- SHA-256 of the producer's `SHA256SUMS` file (250 entries):
  `42caf86cb717b53452633f8609af7ba2f3bc5ffc8cdc4290e1f77dee36fa3776`
- SHA-256 of `README.md` (not listed in `SHA256SUMS`):
  `4de89585555838788e2c4b06c57906431814385dbd8216ce952c3d3253efc5b2`

The JSON samples, README and checksum manifest are copied byte for byte from
the producer at the tag. `crates/wire/src/wire/settings.rs` verifies the
manifest and every sample it lists.

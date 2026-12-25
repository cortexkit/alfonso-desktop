# Magic Context settings schema, per-project maintenance

`settings-schema.json` is Magic Context's served settings schema, copied byte
for byte from `crates/mc-module/assets/settings-schema.json` at the Magic
Context tag `mc-settings-project-v1` (commit
`c3b9775e87106f7aafd5bcde3dd21adade865f9f`, blob
`b5f71a0f28e628473c8b079f791c699e368ec1ed`). `SHA256SUMS` pins its bytes; run
`sha256sum -c SHA256SUMS` here to check them.

It is the raw schema, not the `config.schema` reply around it. It sits in a
folder of its own so the census beside it (`../magic-context.schema.json`,
captured from a running daemon) stays the census: the tests that count and read
every census schema read only the files at the top of `settings-census`.

What changed against the census copy, as far as this app reads it:

- `/dreamer/maintenance_default` is new: a choice between `all` ("Every
  project with chats") and `listed` ("Only projects switched on"), default
  `all`, set only in the user layer.
- `/dreamer/project_settings` is new: a map whose keys match
  `^pj-[0-9a-f]{16}$`, set only in the user layer, each value an object with
  `maintenance` (`follow`, `on` or `off`, default `follow`) and `branches` (a
  list of branch names, default empty).
- `/dreamer/projects` and `/dreamer/branches` are gone from the schema. Magic
  Context rewrites a saved file that still holds them when it starts.
- No setting declares `x-ck-key-kind` yet, the annotation that would mark the
  map's keys as project ids the way model-keyed maps are marked as model ids;
  the app reads its keys as plain names.

`crates/settings/src/panes/settings/rows/project_settings_tests.rs` and
`src/panes/settings/project_settings_tests.rs` read it.

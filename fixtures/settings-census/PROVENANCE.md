# Settings census

These are the settings schemas that CortexKit's modules declare, one file
each, as `config.schema` returns them. They hold no settings of a person.
`examples/settings_probe.rs` gathered them; which build of each module they
came from was not recorded. `SHA256SUMS` pins the exact
bytes of each captured schema. Run `sha256sum -c SHA256SUMS` here to check
them.

The capture covers `basal`, `broca`, `cerebellum`, `cingulate`, `ckbus`,
`claustrum`, `engram`, `inspect`, `magic-context`, `plexus`, `prefrontal`,
`striatum`, `subc-mcp`, `synapse`, and `thalamus-harness`. The census also
included `aft`; its settings guard uses the existing pinned reply at
`../aft-config-schema/config.schema.aft.json` (AFT commit
`b9ced55c9df7fbda9bc1c04faa4a0183ba8abaff`). That reply has its own checksum
and provenance in that directory.

The schemas are the setting inventory. Magic Context's
`/execute_threshold_percentage` is a map: `default` is a key in its default
value and matches the same key pattern as model names. It is not a named
property in the schema.

Striatum's `/consumers` map is the example of nested forms. Its `ladder` array
describes the order of its items, but has **no ordered-list keyword**; the
description is not a mark and does not make the list reorderable. Its `projects`
map has `default: {}` but **no empty-map wording keyword**; the empty value
reads “None”.

## Voice and Media

`colliculus.schema.json` was added later and is not part of that capture. It is
the exact settings schema Voice and Media (`colliculus`) declares in its build
`cde6c1e`, with SHA-256
`04ae67d853a40579879e47a2164f9f4436d9ad0fc336022787c9d7202508e8ce`, which
`SHA256SUMS` here repeats. The bytes were copied unchanged. Its
`/provider_rate_per_min` map holds the batch request limits, keyed by provider
id; the providers it can name come from Voice and Media's `media-provider/v1`
declaration (`../desktop-media-provider-v1`).

# Persona authoring vectors

`save-ops.json` records management requests and their replies from the real
handler. The fixture runs the operations in a sequence so later requests can
name an earlier reply's digest. The case names are labels, not request keys.
The recorder replaces the random lineage ID with `<lineage>` and row timestamps
with `0`; persona digests, selector versions, and reply details are unchanged.

The recorder is `persona_authoring_samples_match_real_handlers`. To regenerate
the file, set `PERSONA_AUTHORING_VECTORS_OUTPUT` to an output path and run that
test. Run it without the variable to compare the handler replies with the file.

`preview.json` records `persona.preview` for a draft, a stored persona and a
named Alfonso, along with diagnostic and request-refusal cases. Successful
replies use a `$ref` into `vocabularies` to avoid repeating the same vocabulary
in every sample. The recorder checks that replies for the `head` target share
one vocabulary and replies for the `quick_session` target share another.

Set `PERSONA_PREVIEW_VECTORS_OUTPUT` and run
`persona_preview_samples_match_real_handlers` to regenerate the file. Run the
same test without the variable to compare with the committed vectors.

`publish.json` records `persona.publish_prepare` for the desktop and paired
phone routes. The recorder replaces the scratch data directory in `path` with
`/data`; the preview is the manifest written to `ck.json`. It also checks the
on-disk release and reloads a prepared fork through the catalog reader. Set
`PERSONA_PUBLISH_VECTORS_OUTPUT` and run `persona_publish_samples_match_real_handlers`
to regenerate the file. The prepare call writes the folder but does not publish
it or produce a catalog approval card.

After running the three recorders, refresh the checksum manifest in the output
directory with `sha256sum preview.json publish.json save-ops.json > SHA256SUMS`.

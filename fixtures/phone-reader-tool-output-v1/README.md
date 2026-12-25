# Occipital's tool-output samples

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-tool-output-v1/` at the
annotated tag `phone-reader-tool-output-v1` (tag object `70331956`, commit
`02f8d80269759be1bee6713610640701146581be`). Every file matches the folder's
`SHA256SUMS`, whose own sha256 is
`ab28dc094e4bcee556c3244e9fa5525bc6ebbcdb332225d040afb03685bcfbee`.
Occipital's own README, which says what each file shows, is `OCCI-README.md`.

A Broca call's exact read carries the text the model was given, not Broca's
stored envelope: text as is, JSON as compact text, a denial or an error as
the lines the model read, with `isError` set for both. A call that returned
files lists them under `media`, each read by its digest as a photo is.

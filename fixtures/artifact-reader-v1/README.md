# Core's artifact reader vectors

Copied unchanged from prefrontal's `test-vectors/artifact-reader-v1/` at tag
`artifact-reader-vectors-v1.2` (tag object `ef1af5495754a463166458fd1ef0bdea97108add`,
commit `9ac3037f4061d1f28b31a13c3569499040ec441e`). Each JSON file was verified against
the tag's `SHA256SUMS`, copied beside these samples. Its SHA-256 is
`b88d5cedab1c35ac777384e3dbf2775a7f93bdd73dfcede82eb8050df1785de1`.

Core's `artifact.get` replies for bytes-only and disk-captured files and for a link, which the reader
reads before showing an artifact a link names; and core's refusal of an
`artifact.read` of a link, which has no bytes (`artifact_not_byte_backed`), as
the wire body's text. The app reads bytes with `artifact.read_range` instead;
its test uses this refusal only to check the explanation the reader shows. The other
read and refusal samples are retained unchanged from the same set.

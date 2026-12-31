# File page recordings before the tag

The terminal and file tools shared the `today/` recordings on 30 December
2026 in a folder named `shared-file-pages-1230`. There was no producer tag or
checksum manifest for that set; the top-level `SHA256SUMS` pins those bytes.

`v0.83.0/` is the publication for the AFT 0.83.0 file pages, renewed on 30
December, with its original manifest and files. Since the renewal, a page shows
the plain reply below its list again, unless the call's detail says
`wholeOutput: true`. Its read example has a root but no computer id,
as can happen when registration supplies no id.

`today/` keeps the producer's template and sample envelope in each JSON file,
renamed for the tool. They come from `today/tool-views-check/` in `shared-file-pages-1230`:

| Tool | Original file |
| --- | --- |
| edit | `tp2_edit_20dfe0eb13e87c68a0d54412e2e9605a3c1ce7935d36acf1c6df8e8660609ef8_1.json` |
| grep | `tp2_grep_0f7a077fe3aee4e28d4cdebb8093776db34692c342ef3b67c3b9e49fe7c31f19_1.json` |
| outline | `tp2_outline_264536293f3baca10d5e6b695baf9a29f71ea74b7e4241ceaed26e3b46e165cf_1.json` |
| patch | `tp2_patch_fa62c9797e5d14436714f5630d15815d2adc1185023a3dcba3f3ed20fc9f0548_1.json` |
| read | `tp2_read_0da9a959f3b60fb7c692d98564ebf8b4733370abdf713150f07b46afecca2cfe_1.json` |
| search | `tp2_search_c01cfa3965f768c100253bb0d59285149d4883f5fa46d7b511cc98e0a7efb70e_1.json` |
| write | `tp2_write_e4b3deed1a39fc2a5b990b319b17e1f19c84c891a770c219d97d9cdefe6181cf_1.json` |
| zoom | `tp2_zoom_0c709b2d562766296a0e4601b4a16304488d2ffff6e8ac4ccfc4b68e1fe9be39_1.json` |

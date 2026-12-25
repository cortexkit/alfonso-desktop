# Cingulate's structured flow-card samples

Copied unchanged from cingulate's `test-vectors/flow-card-structure-v1/` at the
annotated tag `consent-plain-names-v1` (tag object
`175afba3683452932be487e1057101b32a447308`, commit
`4647a01bad585dbe5b04955dd2308223466bc2c5`). The four desktop files and
the producer's `README.md` (kept here as `CINGULATE-README.md`) match their
entries in the producer's `SHA256SUMS`, copied unchanged here. Its SHA-256 is
`21f9eb270292d7d059df39bbf267e10472c4f8de5fe27b25c557e95cf3c04b85`.

Each pair is what Cingulate serves this app for one package card, from a get
and from a list: an update (`update-…`), which carries `warnings` and a row
by row `comparison` with the version the person approved, and a new install
(`install-…`), which carries `capabilities`. The phone's and the requester's
files are not copied; this app reads only its own.

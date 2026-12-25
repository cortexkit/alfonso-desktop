# Provenance

Copied byte for byte from `cortexkit/callosum`, `test-vectors/hub-conflicts-v1/`:

- Annotated tag: `hub-conflicts-vectors-v1.1`
- Tag object: `350638bc75bffe942a8ce7c4a92b7176ad582321`
- Commit: `d970519a7b8e985e6a91962f15810909f0db7377`

`README.md` and `SHA256SUMS` are the producer's, unchanged. The three files
listed in `SHA256SUMS` were verified against it:

```text
b705867a353ad2c68f8d5845c5b54ecc067594520bff44f5056984803377bea2  README.md
b2dece0e750a8a9b2a506301ecaa656148a8647e6390b47b849359620c7be44f  cases.json
6d14658584375a08b58ba0434729d6a1098252db2ec4ca3f2f4fedb5e9d16102  cases-v1.1.json
```

The digest of `SHA256SUMS` itself is
`a7534abca74940caaa79920a624ca646256c32bf1cd56efaa01966455e1ffb97`.

`cases.json` is the v1.0 corpus, unchanged from the tag
`hub-conflicts-vectors-v1.0` this folder was first pinned at. In `no_conflict`,
this computer is its own hub and the paired computer has no conflict to
report. In `conflict`, the paired computer names a different hub, but this
computer's choice does not change. In `unpaired_hub`, this computer knows the
hub's fingerprint and name but is not paired with it.

`cases-v1.1.json` holds the same three replies with one addition: the
`conflict` reply's `hub_conflict` also carries `their_hub_name`, the other
hub's name when Callosum knows one. It is omitted when no name is known and is
never the fingerprint.

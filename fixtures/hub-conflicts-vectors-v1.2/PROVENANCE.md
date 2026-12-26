# Provenance

Copied byte for byte from `cortexkit/callosum`, `test-vectors/hub-conflicts-v1/`:

- Annotated tag: `hub-conflicts-vectors-v1.2`
- Tag object: `8d6f0dcc64874db9454b9481eb0bd51ebe50f5e8`
- Commit: `04621f309b2718e4810211c44a8e07902524a862`

`README.md` and `SHA256SUMS` are the producer's, unchanged. The files
listed in `SHA256SUMS` were verified against it:

```text
0a31b5dc1a989fb8e4add46f6c164971783d92bf3df913ac8c65c02aec09cada  README.md
b2dece0e750a8a9b2a506301ecaa656148a8647e6390b47b849359620c7be44f  cases.json
6d14658584375a08b58ba0434729d6a1098252db2ec4ca3f2f4fedb5e9d16102  cases-v1.1.json
d77f72ab6efb1d5f84f5ec3a43df13c46cb8f1c6140dc5881baa259fff8a485c  cases-v1.2.json
```

The digest of `SHA256SUMS` itself is
`ae4118486f46a32b5ef92e1383abb66a34d81cef1c2b8e50b3bc65eb0ef0c0c1`.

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

`cases-v1.2.json` holds a `conflict` reply with `account_joined_ms`, when a
computer joined the account, on this computer and on the paired one. The row of
a computer whose time isn't known leaves it out.

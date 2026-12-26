# Provenance

Connected Devices' (`cortexkit/callosum`) recording for the version a paired
phone or app names for itself ("The version of a paired phone or app (v1)"),
from `test-vectors/app-version-v1` at the tag `app-version-vectors-v1.0`
(commit `23627cdacd5b9ea1fa345668d57b4b2ccf61869f`).

`README.md` and `devices-read.json` are the producer's, copied byte for byte
and never edited. Before copying, every file in the set passed
`shasum -a 256 -c SHA256SUMS` against the producer's own `SHA256SUMS`, whose
SHA-256 digest is
`bc6199ca5d0d6e2c348ce11cb49811095e6b4bb7300cdac217748b6970a6c193`. The
producer's `SHA256SUMS` lists three files:

```text
e72839753d2ecc5c8de9d82768445a7bc3c3da0007053dcd53570d6023237b0a  README.md
293af1cbabe537654e654ddce877d8f6733030723c66e73ed6fb631960baa065  devices-read.json
c3a3d0e3d8220524d6cc209eb7aa2921fe1871943dd27a2c9f9090aa10d7b8c4  hello.json
```

`hello.json` is deliberately not copied here. It holds session `hello` headers
that phones send to a receiver, not device rows of `callosum.devices_read` or
`callosum.devices_watch`; this app only reads `devices-read.json` (both
operations carry the same device rows). Its digest above is recorded so the
omitted file stays accounted for.

`SHA256SUMS` in this folder therefore cannot be the producer's file: the
producer's manifest lists `hello.json`, which isn't on disk here. Instead it is
this repository's own manifest and holds only the producer's unchanged lines
for `README.md` and `devices-read.json`, so `shasum -a 256 -c SHA256SUMS` still
checks every producer file present. Its own SHA-256 digest is
`c5ad450b309da07a24ed135d6fdc87c4fb25041f76192a0a2725e0405c420424` and is
pinned in `crates/core/tests/pin_checksums.rs` (`manifests`), which then checks
both listed files. `PROVENANCE.md` is the only file here not from the producer.
Names, keys, addresses and times in the samples are synthetic, as the
producer's README says.

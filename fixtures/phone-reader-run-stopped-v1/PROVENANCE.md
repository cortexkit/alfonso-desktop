# Where these samples come from

Copied unchanged from Occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-run-stopped-v1/` at tag
`phone-reader-run-stopped-v1`, which names commit `9ba8a594a27aef2fc3af96c8127ed20ae5b83804` directly. All 4
sample files match the producer's `SHA256SUMS`, whose SHA-256 is
`6c2fa8000d2fe3e6d10e28108e13861164eb54441c94b949d5dcc70eb56a0d5c`. `OCCIPITAL-README.md` is the producer's
unchanged `README.md` under a new name; the producer's manifest does not list it.

The set shows a run that its runner stopped under the runaway-reply rules, for each of the two causes
(`output_limit`, `tool_loop`), and a message that waited behind such a run. The README also lists every
provider code the runner contract names at 0.10.2, which is the whole set a `providerCode` or a `runnerCode`
can hold: Occipital drops any other code.

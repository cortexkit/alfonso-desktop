# phone-reader-run-awaits-v3

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-run-awaits-v3/` at
the tag `phone-reader-run-awaits-v3` (commit
`a0b63c32a5e1794cacd4149d7d964b42cbb729d8`). Every file matches the folder's
`SHA256SUMS`, whose own sha256 is
`2ef504abebd90104e090e97644a1087728ac166fa0b1fc677e955a7ac1b8b3b3`.
Occipital's own README, which is the spec, is `OCCI-README.md`.

What a run waits on, as Occipital serves it in `lastRun.awaits`. Files `01` to
`10` are `phone-reader-run-awaits-v2`'s, byte for byte. Files `11` to `22` add
six retry waits recorded from Broca, each as a `session.details` reply and as a
transcript watch notice: `rate_limited`, `server_busy` and `provider_retry`
with attempt 2 and a 4 s wait, a 1.5 s wait under the 2 s floor, a wait whose
`nextMs` has passed and is left out, and the read once the wait has cleared.
The countdown under a chat ("Retrying in 4 s. Attempt 2.") is tested on them.

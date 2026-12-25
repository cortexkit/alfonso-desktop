# phone-reader-restart-resume-v1

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-restart-resume-v1/` at
the tag `phone-reader-restart-resume-v1` (commit
`4ab60103b8a4eaf8ef76ebc05e0caa40d5ffe327`). Every file matches the folder's `SHA256SUMS`, whose own
sha256 begins `e0c3c24991e6`. Occipital's own README, which is the spec, is
`OCCI-README.md`.

A run paused while its agent's runner restarts (`01`, `02`: `lastRun.state`
`paused`, `reason` and `awaits.reason` `restart`, no `nextMs`), and a run that
ended at the third cut of one step (`03`, `04`: `interrupted`, `reason`
`restart_loop`, no `lastRun.error`), each as `session.details` answers it and
as a transcript watch's notice. Recorded from Broca's `restart-resume-1201`
through Occipital's real handlers.

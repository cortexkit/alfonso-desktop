# agent-archive-v1

Copied byte for byte from `entorhinal/test-vectors/agent-archive-v1` at tag `agent-archive-v1.3` (tag object
`09b49fc2b7fe044a189294bd04491a4a81ff7444`), commit `bb6cab3f115844ef749189e0690635e2549e897f`. The producer's
`SHA256SUMS` verifies every file it lists with `shasum -a 256 -c SHA256SUMS`. Since `agent-archive-v1` only the
archived location row in `roundtrip.json` changed: it gained `archived_on` and `archived_on_name`. Tag
`agent-archive-v1.2` changed the words of the `operator_presence_unavailable` refusal in `admission.json` and
named the archived parts' formats in `roundtrip.json` (`session-bindings/v2`, `test/v1`, and a `formats` map).

Tag `agent-archive-v1.3` adds `protection` to the `agent.archive_targets` reply in `roundtrip.json`.
The SHA-256 of `SHA256SUMS` is `1f1af1c41623f901a58765993d1447ef3809630d2b2c61eaef45b171f406b488`.

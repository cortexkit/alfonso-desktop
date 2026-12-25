# Magic Context's user-command samples, version 7

Copied byte for byte from Magic Context's tag `mc-user-commands-samples-v7`
(ck-mc commit `34d370ee31035fff43680120950d4b506b7ddf99`).
`README.md` is the producer's own.

SHA-256 of the producer's `SHA256SUMS`:
`f5bcd49289a6ada846dc5d73282ac689a8bef14d0395ca3296a848ce07967118`.
Every sample's checksum was verified with `shasum -a 256 -c SHA256SUMS`.

Over v5, which stays pinned beside it (v6 was not pinned here): v6's dreamer
task labels (`describe.json` and `dreamer-run-now-preview.json` name each
dreamer task by the title `dreamer.status` shows); and in v7 Magic Context
no longer declares the `status` command, so a preview or run of it is refused
(`status-unknown-command.json`), and the "Summarize history" preview names the
summarizer `building` while a run is in flight and `paused` during an account
wait (with a "Waits for" duration) or after a failed run
(`wrapup-preview-building.json`, `wrapup-preview-paused-account-wait.json`,
`wrapup-preview-paused-failed-run.json`).

# How a run ended, as a chat's reader reports it

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-run-endings-v1/`, at the
annotated tag `phone-reader-run-endings-v1` (tag object
`7f9e6fe80d984b49af9f2fce0c5522d32d9e2acf`, commit
`e5c2ef532d4bc010fa32aaf99c5ff4ba89022131`). Every JSON file matches the
`SHA256SUMS` beside it, whose own sha256 is
`d8053c0333afb42f14bbefd0ea0bdbd3a925c52b6775de77a2e28b520dbc3b44`.

Thalamus's OpenCode 2 runner recorded the numbered sets against a real
OpenCode 2 server; Occipital served them back. Each has the session's details
(`NN-*-details`) and its newest page (`NN-*-newest-page`), and the page's
`lastRun` says how the session's last run ended:

| Set | `lastRun` |
| --- | --- |
| `01-completed` | `completed` |
| `02-max-steps` | `max_steps`, with a call the step limit left unrun |
| `03-error-provider` | `error`, `error.class: "permanent"` |
| `04-error-compaction-unavailable` | `error`, `error.class: "compaction"` |
| `05-completed-tool-not-offered` | `completed`, with a call to a tool not offered |
| `06-cancelled` | `cancelled` |
| `07-interrupted` | `interrupted`, `reason: "runner_crash"` |

`S1` to `S9` are details only, built by hand from a recorded session with the
ending changed, for endings the runner doesn't reach yet: a run still going
that waits (`active` with a `reason`), a paused run, a full context, and
failures with other `error.class` values, some with `retryAfterSecs` or
`resetsAtMs`. The app reads no session details; its tests take the `lastRun`
object from these files, which has the same shape a page and a watch notice
carry.

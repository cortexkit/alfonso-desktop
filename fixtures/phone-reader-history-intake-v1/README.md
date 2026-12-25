# A moved chat whose history is still coming in

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-history-intake-v1/`, at
the annotated tag `phone-reader-history-intake-v1` (tag object
`dce88632a3988892bb10d5180d8734b51f6c5618`, commit
`ec63648d58526d7a5713e1cb6cb072b17750d633`). Every JSON file matches the
`SHA256SUMS` beside it, whose own sha256 is
`e5a797fe7e5bcb965dc84af00df1fe503033fe9bb63296995b113d0580b12b27`.

When a chat moves onto a runner, the runner takes in the history its old
host held, oldest first. Until it's done, Occipital marks `session.details`,
the newest page and claim answers that carry the session's facts with
`historyIntake: "running"`; any value counts as running, and once the
intake ends the member is absent. The rest of the history goes in under the
same page `version`, so an app reads the newest page whole when the mark
goes, rather than claiming against what it holds, and doesn't keep a marked
page as the chat's latest.

- `01-details-intake-running`: `session.details` while the intake runs.
- `02-newest-page-intake-running`: the newest page then, the two oldest
  messages, marked.
- `03-newest-page-intake-done`: the newest page afterwards, all four
  messages under the same version, unmarked.

`<name>.json` is the whole response body and `<name>.request.json` the
request's `{method, params}`.

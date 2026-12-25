# Where these files come from

Agent Coordination's recorded replies, copied byte for byte.

- Repository: `cortexkit/prefrontal`
- Copied before the set had a tag. It follows `quick-sessions-v1.3`.
- SHA-256 of `SHA256SUMS`: `25807c92d460d2851874bfc55d1e9069d163aaf34a97b59f6e369de74fb6dc78`

It adds a session without a project: in an empty folder of its own
(`open-without-project.json`) or in a folder the person picked
(`open-picked-folder.json`), the three refusals of a picked folder
(`refusals.json`), and a title on every row.

Read by the tests of `crates/wire/src/wire/quick_sessions.rs`. `folder.json` is
what Chat Views asks for; the app doesn't.

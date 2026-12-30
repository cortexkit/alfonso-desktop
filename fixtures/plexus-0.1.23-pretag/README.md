# Samples of Service Connections 0.1.23, not tagged yet (commit 8314219ba)

0.1.22 was never published; these sets replace `samples-0.1.22-pretag`. New since the public 0.1.21:

- `person-action-rules-v1`: in the history, a call that asked has one row, and its state says how it ended ("Waiting for your answer" only while it waits).
  `history-of-calls-that-asked.json` is new: real calls that wait, were allowed, were not allowed, ran out and were withdrawn, over two pages.
- `damaged-store-v1` (new): health and a refused call while the database or a list beside it is damaged.
- `card-words-v1`: the card of a tool whose service doesn't say what it does (`may_change_data`, `effect_unknown`).
- `operator-questions-v1`: the "Verify it's you" questions with their words, in the shape of `operator-confirm-words/v1`.
- `plugin-access-v1`: `list-mail-limit.json`, the row of a Fonso whose Gmail is limited. The mail feature is switched off in 0.1.23, so no app gets it yet.
- `connections-local-mcp-v1`, `connections-app-v1`: only clearer English in the questions.
- `history-given-v1`, `history-removals-v1`: one report each with `by.verified: true`.
- `rules-prepare-v1`, `shared-permissions-writing-v1`, `keep-permissions-v1`: signing for several computers.
- `permission-words-v1`, `reasons-v1`: the new phrases in the published list (known in `alfonso-rules` 0.43.0).

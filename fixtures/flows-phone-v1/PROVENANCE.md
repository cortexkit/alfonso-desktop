# Where these samples come from

Copied unchanged from basal's `test-vectors/flows-phone-v1/` at the annotated
tag `flows-phone-v1.10` (tag object `21a9ca0f47146fbddd3ea835e9b8deab654c96dd`,
commit `78ac1d4cdc6b0806ac0d869486ad41f63ed000d4`). Every sample file
matches the `SHA256SUMS` beside it, whose own sha256 is
`8bfacd0f0b919b5b11576a6fef3b41f6d9ed05d73d720fc97abea4f1c7bfcd72`.
The set includes schedules, events, a first-match ending, the creator of a
flow and an installed Catalog template beside a copy of its earlier version.
The approved version stays in service while a different version waits for
approval or needs a key.

v1.6 added an optional `persona.title` on overview and details entries, and
`made_by.persona_titles` beside `made_by.personas` in `flow.templates`.
v1.7 adds an optional `managed_by` on overview and details entries, present
when a persona or a module keeps the copy in place, so the copy is turned
off rather than uninstalled. Four files are new
(`overview-managed-by-persona.json`, `overview-managed-by-module.json`,
`overview-own-remind-at.json`, `overview-own-docs-proposals.json`); five
changed only by the added member.
`README.md` beside this file is basal's own description of the cases.

Unary success files are reply bodies from basal's real handlers; on the
wire basal wraps every unary success body as `{"result": body}`. The
`overview-watch.json` sample contains bare `app-read-watch-v1` notices,
whose snapshot bodies are the unwrapped overview bodies. The `refusal-*`
files are refusals, shown as `{"error": {code, message}}`; on the wire they
come back as error frames with that code and message.

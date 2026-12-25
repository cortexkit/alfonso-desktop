# phone-reader-request-context-v1

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-request-context-v1/` at
the annotated tag `phone-reader-request-context-v1` (tag object
`419b2ea9046464d596b880ea97242a4afe342870`, commit
`f7d37ba56460fd960d05ed944e197613e74b98c0`). Every file matches the folder's
`SHA256SUMS`, whose own sha256 is
`98fd22e9aee8d0b0406c2db0dd942bd5b594060eb6b1627404c3c2c878cd101c`. Occipital's
own README, which is the spec, is `OCCI-README.md`.

What the apps get from `session.request_context`: the system text and the
tools a session's model is given, from the plan in force on the session, on
OpenCode 2, Claude Code and Broca, and the refusals (`no_plan`,
`context_not_ready`, Pi's `unsupported`). `crates/wire/src/wire/plan_view.rs`
decodes them; the context parts window (`src/context_parts.rs`) draws the
System prompt and Tool definitions rows from them.

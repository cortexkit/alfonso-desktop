# phone-commands-v3

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-commands-v3/` at the
annotated tag `phone-commands-v3` (tag object
`e6016fd280641ed704a687b5aad44f0a23fc21bd`, commit
`2cea71550c47011d1857a3868042373c3975a821`). Every file matches the folder's
`SHA256SUMS`, whose own sha256 is
`f8df7bcb457b759e1d076e609550511eb8dfda4024bdecd8317ffe82a0ea480b`.
Occipital's own README is `OCCI-README.md`; `SHA256SUMS` still names it
`README.md`.

What `phone-commands-v1` and `phone-commands-v2` don't hold: AFT's `status`
command on an OpenCode 2 chat and a Broca chat, and its `not_bound` answer
for a chat with no project; Magic Context's Summarize history (`wrapup`),
the first command with a setting (`messages_to_keep`), its preview with that
setting at 20, and its `not_managed` answer. No `wrapup` run is recorded,
because a run would have summarized a real chat's history.

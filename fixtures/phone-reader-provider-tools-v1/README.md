# A tool call the model's provider ran

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-provider-tools-v1/`, at
the annotated tag `phone-reader-provider-tools-v1` (tag object
`551327cb3ead8455172b6aa01636240fdf41ca15`, commit
`772eae4b55099cc7cb2ae4d16bf4a3a125c41607`). Every JSON file matches the
`SHA256SUMS` beside it, whose own sha256 is
`84f113111abeaa36a35bb1b9e7c8dea3d455f5b3b8938593fddd3a3839317c94`, as the tag
message names.

The desktop reads `providerExecuted` on a tool part and draws such a call as
what the provider did: a web search as "Searched the web" with what it
searched for, any other such call with a cloud icon. The set's call is a
stand-in, a `bash` call marked as run by the provider, since no chat holds a
real hosted search yet. Tests in `crates/wire/src/wire/transcript.rs` read
both files.

Occipital's own notes on the set follow.

## phone-reader-provider-tools-v1

How a tool call that the model's provider ran itself reaches the apps: a hosted
web search, for example, which nothing on this computer ran. Its tool part carries
`providerExecuted: true`. A call this computer ran leaves the member out.

The set is served through Occipital's own frame loop on a paired phone's route,
over the recorded OpenCode 2 session in
`crates/occipital-module/tests/data/runner-pages-opencode2-v1/` (Thalamus's tag
`runner-pages-opencode2-v1`). One thing is changed: its `bash` call is stored with
`executed: true`, which is how OpenCode 2 stores a call its provider ran. The
runner contract (llm-runner 0.8.10) serves that as `provider_executed` on the
call's display parts. So the call is a stand-in for a hosted tool. Everything else
is as recorded, and the chat text is the recording's probe text.

`NN-*.request.json` is the request the app sends, and `NN-*.json` is the reply body
it receives.

| Files | What they show |
| --- | --- |
| `01-newest-page` | The newest page. Message 2's tool part (`callId: "call_probe"`) has `providerExecuted: true`, beside its usual members. |
| `02-exact-read` | The exact read of message 2, with the same mark and the call's whole output. |

Such a call has no `schemaPin` and no tool provider module, so it never gets a
template or tool records. Broca stores no tools its provider ran, so the mark
appears only on OpenCode 2 chats today.

`SHA256SUMS` covers every file except this README. A test in `occipital-module`
(`broca::tests::opencode2_pages`) serves the set again and fails if any byte
changes.

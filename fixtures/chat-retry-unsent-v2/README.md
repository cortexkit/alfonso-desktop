# Chat Views: retry the original message by id

The recorded requests, replies and `SHA256SUMS` were copied unchanged from
`fixtures/chat-retry-unsent-v2/` in Alfonso Desktop at commit
`a18a1d00e18426f7348f9fb301df5c80b9926ec6`. The JSON
files are also byte-for-byte copies of `crates/chat-outbox/fixtures/retry-unsent/`
in Alfonso Rules at `bd6fabb6b3c371b8295a1cd548faea3ab015871e`.

The requests refer to the original message and its replacement id, without
sending either its words or files. The model-change request also carries the
reviewed selection. The replies cover accepted, already accepted, and refused
requests, including a refusal when Chat Views no longer has the whole message.

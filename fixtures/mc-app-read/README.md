# Magic Context app read samples

Copied unchanged from the magic-context repository's
`crates/mc-module/testdata/app-read-samples/` at tag `mc-app-read-samples-v2`
(commit `db6b3e86f6984c6de0c6c3967cef76e9e30efc89`). Each file is one
recorded exchange with Magic Context's app read service (`mc-app-read`,
version 1), served by its real handlers: `{name, request, response}` for an
answer, where `response` is the reply body as served, or
`{name, request, refusal}` for a refusal, with its code, message and detail.

Only the operations the app reads are copied. They match the `SHA256SUMS`
beside them in that tree:

    session_data.read/        a session's token breakdown, and its meta row
    context.states/           what each message of a session is in context
    context.compartment/      one compartment's summary
    context.watch/            notices naming the sessions that changed

`session_data.read/meta.json` is new at `mc-app-read-samples-v2`, with
SHA-256 `a5e7e715d5dc5fb2e99308b392c0cd811eb20e6087428b31b7a5c801422b8271`.

`context.watch/` is copied from tag `mc-app-read-samples-v3` (commit
`0d8ab0d188129629be5df69b6eb641a67d5c8b2e`), whose `SHA256SUMS` hashes to
`9401dee39817d2ec0ff9c69a83ba6b9ebc38cdb9d9447047222346cbedf3bbc9`. Its
`response` is one notice, as the service sends it; the `management-*`
files are the wrapped form the phone's surface sends, which this app's
route does not. Every other file is byte for byte the same at
`mc-app-read-samples-v3` as at the tag it was first copied from.

The README beside them in that tree describes what each sample covers.

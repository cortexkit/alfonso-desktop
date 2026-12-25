# usage-steps-v1

These samples are copied unchanged from the published crate
`cortexkit-usage-steps` 0.2.6, commit
`eaa2b4062ae45b4f917a2aaf251427f4733cac4e`, under
`test-vectors/usage-steps-v1/read/`. The sample set's `SHA256SUMS` was checked
against both files:

    12a7ed1ecd5c8de3ecbc8e8702506420c5e16319409491971948de457587a6c9  reply-page.json
    7be4ff0ea04a2be7aa42d8843e7c5f56f7c28344ee497a43f1b8e8eb85090d64  row-message-id.json

`reply-page.json` is byte-identical to the previous 0.2.2 pin, so it did not
need replacing. It is one `usage.steps.read` reply: eight rows over five
sessions, one row sent twice, and every verdict. The app's tests fold it into
the step feed's sessions, whose steps each Alfonso's Cache pane draws.

`row-message-id.json` is a Pi row whose host message id differs from its
opaque step reference. The core's tests check that the message id survives
decoding, so the step log can find that message's counts. All sample values
are invented by the crate's authors.

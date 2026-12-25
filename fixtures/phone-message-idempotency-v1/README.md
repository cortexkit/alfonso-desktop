# prefrontal's message idempotency vectors

Copied unchanged from prefrontal's `test-vectors/phone-message-idempotency-v1/`
at tag `phone-message-idempotency-v1` (commit
`76bb70c3ca5b9c6c642adfc0cbddb4a99ab19421`). They match the `SHA256SUMS`
beside them in that tree:

    3dcbb398f3bd02519afc8dc31862e66d87cb878ace50f10aa5d609766fe5aa80  first-enqueue.json
    793cf8be7d400e85244c19e8fffe0e976aed9b4078cf8eea416e8667481ec7af  repeat.json
    17d7d6480daf94995b5248aafada3b73521e641d0b66e34285611ef6b62e78f5  conflict.json
    a187c1ee9d007fd807af50ca4af4198ad5c8c8259e2845914a68c82bf064a9d7  transcript-page.json
    db5a07f1f2e86172f37a65c66a9b6ee61a70ccf49ce5af235b24cb0873a3d636  attachment-first-enqueue.json
    4f843612c96c1ebdc62d0d621086b3787ee7551bfdbd9741a8fc11c34fae9998  attachment-repeat.json
    cd0a4b67e10702b9c8b23e4fd43ac1eff1afa72804603ad336827ad1222a6595  attachment-conflict.json

Each records a `session.enqueue_user_message` request with core's reply or
refusal: a first send, the same send repeated under its `clientMessageId`,
which core takes once, and different text under that id, which core refuses.
The `attachment-*.json` records do the same for a message carrying a photo
the phone uploaded: a repeat under a new upload of the same bytes is taken
once, and different bytes under the same id are refused.
`transcript-page.json` is the session's transcript afterwards, with the sent
message tagged by its `clientMessageId`. The requests carry the fields core
stamps for a paired phone; the app sends only `session`, `text`,
`clientMessageId` and, for a message with files, `parts`. Replies are bare here and arrive wrapped in
`{"result": ...}` on the wire.

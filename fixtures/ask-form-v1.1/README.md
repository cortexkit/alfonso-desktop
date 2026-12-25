# Core’s ask-form-v1.1 vectors

Copied unchanged from prefrontal’s `test-vectors/ask-form-v1/` at tag
`ask-form-v1.4` (tag object `2b145a666fc1c4072babdc4747010e4cd989f1f6`, commit
`914bbce6d6072fc76e9f46957fcb2b6979377097`). Each file was verified against the tag’s
`SHA256SUMS`, whose SHA-256 is
`4291d09c9ceff8813d5071bb7451de9ecc9625720af7f93767cd60ddcedb8c5c`.

    13ef7046c8f614c54245e008214d7df8ae340df05e956bab842554368c4d4264  legacy-records.json
    11c89035841d2576d301a63cac3543486155d1fb635cf93df6a4acaeb0ae1dd2  legacy-replies.json
    08685d7b3eaac423c999791fc85bb44ac0de575c84441ac47a9e59f2addeb493  persist-answer-revised-legacy-conflict.json
    3d3af06703d12944b0b307f7492054ef6dbafc13619ea29f4fa6a4fe1be48983  records.json
    0b9f6742342f9bba91dc36f98801ec661d3655368a1372d4d58d4bebc8287b67  replies.json

They hold asks as core stores and serves them: single questions with options,
a recommendation and a default, forms of several questions, and the same asks
in the shape stored before forms existed.

`replies.json`'s `persist_answer_revised` is core's refusal of an answer that
named an older revision of an ask still open (`ask_revised`), carrying the ask
as it now stands. `persist-answer-revised-legacy-conflict.json` is the same
refusal as cores before `ask_revised` send it, under `conflict`: only the
carried ask, which has no `answeredAt`, tells it from an ask already answered.

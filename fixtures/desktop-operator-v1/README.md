# Core’s desktop-operator-v1 vectors

Copied unchanged from prefrontal’s `test-vectors/desktop-operator-v1/` at tag
`desktop-operator-vectors-v1.15` (tag object
`b91755797a34f250d126d0d8f07fd8af988663ab`, commit
`b7865e146bfaf6a67c5c6e5bc635d5a0c71e949b`). Each file was verified against the
complete producer `SHA256SUMS` in
`../shared-rooms-replies-v1/desktop-operator-v1/`, whose SHA-256 is
`7885de35f52720127b9741687e6615f4a259aa256058cbc2c2e87286d53aba5d`.

That tag is the first to hold both the newer room replies and the ask list
in its newer order: prefrontal lists waiting asks by `askedAt` and then by id.

Each file holds a request this app sends to prefrontal-core over a plain local
connection, and core's reply, captured through core's real serving path: the
asks waiting on the person, an answer that picks an option, an answer typed as
text, a question to the agent about an ask, which leaves it open, a dismissal,
which ends one with no answer, the rooms the person can see, and a post to a
room as the person. Every pending ask names the Alfonso that filed it
(`askerAgentID`) and says where core delivers it (`deliver`). Core records
both answers as given by `operator:local-direct`, its name for the person
answering from an app on this computer over a plain local connection. The post
answers with a committed receipt. The room list answers with a `rooms`
envelope and includes `pending` only when there is something pending.

`ask-get-without-residence.json` and `ask-list-without-residence.json` are an
ask from an Alfonso that has no running session: it still names its Alfonso
in `askerAgentID`, from the session's saved registration.

`refused-store-busy.json` is core's refusal when its store is briefly
saturated and it can prove the request wrote nothing: `store_busy`, with the
wait before sending the same request again in `retry_after_ms`.

`ask-persist-answer-form-single-own.json` and
`ask-persist-answer-form-multi-own.json` answer a form's choice question in
the person's own words: `{"own": text}` in a single question's place, and one
such element among a multiple choice's option ids. Core stores them so in the
ask's `rounds`. The five `refused-form-own-answer-*.json` are core's
refusals, `invalid_answers` with a reason per question: words that are blank
once trimmed (`own_answer_empty`), longer than 200 characters
(`own_answer_too_long`), two own-words elements in one answer
(`own_answer_repeated`), and words that aren't text or an object with more
than `own` in it (`wrong_type`).

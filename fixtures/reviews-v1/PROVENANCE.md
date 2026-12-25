# Core's review vectors

Copied unchanged from prefrontal's `test-vectors/reviews-v1/` at tag
`reviews-vectors-v1.7` (commit `e7595c0ff1`). `SHA256SUMS`, the samples and
`README.md` are the producer's, byte for byte.

- sha256 of `SHA256SUMS`: `60fc2b72389f9c93f43cdeff1efd278fbc32c1b473c14fe81b75894d8f9aa6dd`
- sha256 of the producer's `README.md`, which `SHA256SUMS` doesn't list:
  `5909ba137f3ec277a1fe755d3ad200350cc948d835dea6cc225713c48c707f3e`

`crates/wire/src/wire/review_vectors_tests.rs` replays every exchange in them.

Each holds requests to core's `review.*` operations and its replies, kept
bare here and wrapped in `{"result": ...}` on the wire: `review.get` of a
review of an attachment, with two rounds and two notes; the agent's reply in
a note's thread; a note marked won't fix with a reason and then opened again
with `review.set_state`; a review of a code change, naming its files with the
agent's confidence in each; and core's refusals, among them a reply over its
8,192-byte limit sent with `review.respond`. From v1.4 the set also holds the
person's own reviews: `review.create` of a file and of an attachment with
quoted-text and line anchors, the same request again with its `sendId`, a
second round with `review.round`, and `review.list` finding the review of a
path or of an attachment on one question. From v1.5,
`artifact-earlier-ask-revision.json` holds a question revised from one file
to another: notes on each version open a review of that file, the reads by
the question and the earlier file's id answer with that file, the question's
place answers with the newer one, and a file the question never carried is
refused. From v1.6, artifact review subjects can name the file's MIME type and
byte count. After v1.6 the set also holds a round's refusals while the Fonso
moves to another computer (`moving-refusal.json`) and after it
(`moved-refusal.json`, and `moved-kept-refusal.json` where rows of the review
stayed behind); a round whose second note is too long, named by its place
(`note-too-large-refusal.json`); and what a watch of a review shows of a state
and of a round (`watch-state-event.json`, `watch-round-event.json`). The app
reads the replies to those two changes; it opens no watch. Values that differ
between runs
are written as markers such as `<review-1>`. The agent messages these samples
also hold are the agent's, which this app doesn't read.

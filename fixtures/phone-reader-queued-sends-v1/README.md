# Queued and unsent sends (`queuedSends`)

`queuedSends` lists app sends the harness accepted whose message has not been
received yet, and sends that ended without being delivered. It is an array,
oldest first, of at most 20 entries; when more exist the reply also carries
`queuedSendsTruncated: true`, and the member is absent when the list is empty.

| Member | Meaning |
|---|---|
| `clientMessageId` | The id the app sent with the message. |
| `effectId` | The send's receipt id, as `session.enqueue_user_message` answered it. |
| `acceptedAtMs` | When the send was accepted. |
| `state` | `queued` (accepted, not yet stored as a message) or `unsent` (ended undelivered). |
| `reason` | On `unsent` only: why it ended. |
| `endedAtMs` | On `unsent` only: when it ended. |

An `unsent` entry stays listed for 48 hours after it ended. A delivered send
leaves the list. Delivery is checked every 5 s, so a send can still be listed
`queued` for up to about 5 s after its row appears in the transcript. Match
entries to rows by `clientMessageId`.

Known `reason` values are `superseded`, `expired`, `template_part_gone`,
`session_ended`, `hold_expired` (still waiting after 8 days), `steer_expired` (a
steer's window ended), the runner's own reason for ending a run, and `not_sent`
when the runner gave none. `reason` is an open string: unknown values read as not sent.

Where `queuedSends` appears:

- Every `session.transcript_page` reply, whatever its verdict, including `matched`.
- `session.details`.
- Transcript watch notices that carry a page or a claim answer.
- A bare notice, `{"queuedSends": [...]}`, sent when only the list changed (`[]`
  means it emptied). Only watches whose request carries `acceptQueuedSends: true`
  get these bare notices.

Files in this folder:

| File | What it shows |
|---|---|
| `00-warmup-details` | Details before any send: no `queuedSends`. |
| `01-newest-page` | The page before the sends. |
| `02-transcript-watch-opted-in` | A watch with `acceptQueuedSends: true`. Notice 1 is the claim answer with no list yet. Notice 2 is a bare notice listing the first send. Notice 3 is a claim answer whose new turn is the first send's stored row (same `clientMessageId`), while that send is still listed `queued` (the delivery lag above). Notice 4 is bare, listing both sends. Notice 5 is bare, listing the second only. Notices 6 and 7 are claim answers carrying the second send. Notice 8 is bare, `[]`. |
| `03-transcript-watch-plain` | A watch without `acceptQueuedSends`: no bare notices, but its claim answers carry the list. |
| `04-send-first`, `05-send-second` | Two `session.enqueue_user_message` requests and their receipts, sent while the first turn ran. |
| `06-newest-page-while-queued`, `07-details-while-queued` | Both sends listed `queued`. |
| `08-newest-page-after-delivery`, `09-details-after-delivery` | No `queuedSends`; both user rows carry their `clientMessageId`. |
| `10-unsent-entries.synthetic.json` | A synthetic bare notice (not recorded) with two `unsent` entries (`hold_expired`, `not_sent`) and one `queued` entry, showing the `unsent` shape. |

`.request.json` files hold request params, `.json` replies are bodies as served,
and `.timing.txt`, `.open.txt` and `.end.txt` are timing and subscription lifecycle
records from the original capture, not chat text.

The replies' form was recorded from Chat Views. Every letter in the texts was replaced by `x` (capitals by `X`) in this repository, so the checksums are ours.

`SHA256SUMS` is this repository's manifest of every file in this folder except itself, including this README, and `crates/core/tests/pin_checksums.rs` pins it.

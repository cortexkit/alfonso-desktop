# Core's notices to the person: app samples

Requests and replies recorded from core's real handlers for `notice.list`,
`notice.read`, `notice.dismiss`, `notice.mute`, `notice.unmute` and
`notice.watch`, and the per-Alfonso and fleet-wide `unreadNoticeCount` on
`fleet.status_watch`.

Copied unchanged from prefrontal's `test-vectors/notice-app-v1/` at the tag
`notice-app-vectors-v1.4` (commit `8685445ee924a97166307e498e9a8ee976f9f91c`).
The tag's `SHA256SUMS` has sha256
`36243ab562aa981afddef8737004672cf10a9afe40e9cbf7b6c4c30d70d8beab` and lists
these files as:

    1d852291e28d769897868d340b5ae68050d43fc0c62582a891c124e28e8a5e1d  notice-app.json
    dc90c26a34c8d0c6472020ffbe1e1369da65c3b11bca0e5c5e42befcebda3f20  notice-watch.json
    973e31a6be7fa712d7125e5a530e40a7c22c246b51b4eb6e2042bba07c39e783  notice-fleet-watch.json
    7f252d63d3ee8900b6a73513c81664bb036993703c028df7bd389a9ad0be3c8d  notice-attachments.json

- `notice-app.json`: the five app operations: repeats, a resolved notice, a
  rate-limited one, a page with a cursor, the refusals `notice.not_found`,
  `notice.mute_invalid` and `notice.cursor_invalid`, and a system notice
  whose `prefixLabel` names its kind in words ("stuck work"), then a mute of
  that kind, whose reply and listing carry the same `prefixLabel`.
- `notice-watch.json`: the watch's opening resync, then its `changes`
  notices after a notice is sent, muted by kind, and dismissed, and after a
  system notice with its `prefixLabel` is sent and its kind muted. Core's sample
  recorder writes every version and sequence number as null and the
  incarnation as zeros, so the file doesn't change with how many commits a
  test made. A live watch sends integers, which the decoder requires, so the
  tests put numbers back before decoding.
- `notice-fleet-watch.json`: unread counts on fleet rows and for the whole
  fleet. The recorder wrote its fleet cursor as null too, and the test adds
  one.
- `notice-attachments.json`: one `notice.list` reply for a notice whose
  sender stored every attachment form core accepts, with what was stored
  beside it. Core serves each attachment as an object with exactly one of
  `url`, `path` or `artifact_id`, plus an optional `title` and `mime`,
  whatever the sender stored, and leaves out an entry with none of them.

# Core's room read state samples

Copied unchanged from prefrontal's `test-vectors/rooms-operator-read-v1/` at
tag `rooms-operator-read-v1` (commit
`564e106845b96759be63e003ab0cb3aa046a415d`). They match the `SHA256SUMS`
beside them in that tree:

    85a9de9e6f66011004f81b0619a902e6508a29d7117b245539afacf80feb27c1  mark-read-older-through-seq.json
    0b6ab618bb20902bd21b74fdf17881859748666c347379676b115cae49057728  mark-read.json
    73223bfc63355811b012afdcc4077b0c544f8cec291273b6eb132bfc0d92c5fb  rooms-list-after-mark-read.json
    4b287f393f531a5ce30e944d9746cc8b8cf543c34883cf4653be34bbb69917d7  rooms-list-unread.json

`rooms-list-unread.json` is one `rooms.list_for_user` row with the person's
`unreadCount` and `mentionCount`, and `rooms-list-after-mark-read.json` is
the same row after a post was read, leaving only an `@all` post unread.
`mark-read.json` is a `rooms.mark_read {roomId, throughSeq}` request and its
reply, and `mark-read-older-through-seq.json` asks for an older position,
which core answers without moving it. The list rows are as core serves them,
without the success body they arrive in. The tree also holds the room's
member row and core's push payloads for mentions, which this app's tests do
not use.

From the same folder at the later tag `rooms-operator-read-v1.4` (commit
`c6ebf1f02ff5ca0603c611c50b58722af66c60a2`):

    d4886a4f367c0a25c03b103e9fec2c3e5f0187c8b0acc1579347c0dd79a4fcd3  rooms-read-mention-event.json

One post mentioning the person as `rooms.read_for_user` returns it, with the
`deliver` destination core recorded for the mention: `phone` here, because
the sample has no fresh presence report from a desktop.

`rooms-read-mention-event.json` is the copy at commit
`b7865e146bfaf6a67c5c6e5bc635d5a0c71e949b` (tag `rooms-operator-vectors-v1.14`),
where the post it reads gained its `eventId`. The other files are the same
bytes there.

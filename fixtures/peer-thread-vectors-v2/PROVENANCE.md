# Prefrontal's `peer.thread` replies, second set

- Producer: prefrontal, `test-vectors/peer-thread-v2/`
- Tag: `peer-thread-vectors-v2`, tag object
  `684ee9a4fab537d0caa6ed8fa18493d0479bb861`
- Commit: `b779fa2bc51cb9fc2edc648a30bbf7fd5f87f618`
- SHA-256 of the producer's `SHA256SUMS` file:
  `76622b24cf02211cc2cd86a876a1ff0657d0786b1b870a676cdbc2150bab37db`

The 14 JSON files, `SHA256SUMS` and the producer's `README.md` are copied
byte for byte. This set adds to the first set:

- `around: <message id>`: the reply is that message with the messages before
  and after it, newest first, with two cursors: `next` for older messages
  (sent back as `before`) and `newer` for later ones (sent back as `after`).
- `urgency` (`high`, `medium` or `low`) on every message.
- Refusals: an unknown or discarded `around` is `not_found`; a message of
  another pair, two of `around`, `before` and `after` together, or a cursor
  used in the wrong direction is `invalid_request`.

The conversation dialog uses this set for opening at a card's message and
paging in either direction. It requires a Prefrontal build that accepts
`around` and `after`.

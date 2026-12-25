# Prefrontal’s operator room replies

The complete sets in `desktop-operator-v1/` and `rooms-operator-v1/` are copied
unchanged from Prefrontal’s `test-vectors/`. `desktop-operator-v1/` is at
`desktop-operator-vectors-v1.16` (tag object
`6ecab9dd3aa7a396149257d7786a638d3f8ea642`, commit
`addb8130ed4eb614e4df8684906f852182cdd54a`). `rooms-operator-v1/` is at
`rooms-operator-v1.17` (tag object
`fd639b80c8dcd872b0553dc708e1d8771c30170c`, commit
`91fe9b1fde8e4493400365cb5312b40d88e2c7f5`). Since
`rooms-operator-vectors-v1.15` (commit
`9762b5cb05145ca4d6eb78dcd0f49b51efaeb276`):

- `invite/remote-*.json` records a shared invitation by name or by agent id.
  The member's session changes without a new post. A refresh at the same
  sequence gives the updated roster, and the original events keep their labels.
- An Agree can name the post it answers.
  `lifecycle/local-signal-agree-on-post.json` sends `rooms.signal` with `seq`;
  `lifecycle/local-signal-agree-timeline.json` is the read that follows, whose
  signal event and board reaction carry `targetSeq`;
  `lifecycle/local-signal-agree-bad-target.json` is the refusal
  `signal_target_not_post` for a `seq` that is not a post. The untargeted
  `lifecycle/local-signal-agree.json` keeps its bytes.
- Prefrontal removed member caps: `lifecycle/member-cap.json` and
  `invite/member-cap.json` are gone, the channel and meeting reads no longer
  carry `memberCap`, and `lifecycle/member-cap-camel-refused.json` records the
  refusal of the retired `memberCap` spelling on create.
- The person in the samples is the made-up "Robin":
  `post-stored-name.json`, `lifecycle/read.json` and
  `lifecycle/read-lifecycle-rejected.json`.

The `room-repair-v1/` set
comes from commit `4f897d7620ac434483b5cd7c8858ec9f2dda92f3`: its collided
and gapped reads gained event IDs there;
the other JSON bytes match the `shared-rooms-replies-v1` tag (object
`3eb4ab49235260ec52254ad0c5b796a6f13f8fc3`, commit
`4d8a4c8f0fb4a0c3e60818525717dfb7410987d7`).

Each folder keeps the producer’s README and `SHA256SUMS`. The SHA-256 of each
producer manifest is:

    20ac981510dc8c03db92da3fb66fc0ed82f0fb334742f63417dfbeeeea8b76f4  desktop-operator-v1/SHA256SUMS
    b35b099b549744ed3bc619c94c4a24323824e0e674463c82188e4b5e272588ad  room-repair-v1/SHA256SUMS
    0036ec195ce67cfa0350fd4e55737c378aacd16287269b564124e4afe15e9b7f  rooms-operator-v1/SHA256SUMS
    55771fc01141bde97c0ec86823b7621c28b88ff175911547523b56d9802d2e52  rooms-operator-v1/invite/SHA256SUMS
    9a20bfef20e3a8a3b519c2988bd64684ea048d59acc73a0cda21143c1bea4f38  rooms-operator-v1/lifecycle/SHA256SUMS
    55b169b29fde809f5390455f602f39eff4e6597b34a10635ab862dd27b7ec3d8  rooms-operator-v1/remove/SHA256SUMS

Operator writes that append a room event return a receipt. On one computer it
is committed immediately; a shared room may take time to commit or reject it.
Room reads and the posts watch carry the event ID that ties them to that reply.
The list returns `rooms` and includes `pending` only when there is something
to show. The app expects the same receipt and list forms for rooms on one
computer and for shared rooms.

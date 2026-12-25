# Where these files come from

Copied byte for byte from Prefrontal's `test-vectors/rooms-operator-v1/` at
tags `rooms-operator-v1.18` (tag object `48218d26c66ee1ca56d3872af17a5ff48b222c0e`)
and `rooms-operator-vectors-v1.18` (tag object
`1043020f75cbceeffab14b0eadcb8ac6b39631fd`), both at commit
`7bd4e8f6aa5370fa290ffb8523cc9dca93ef363a`. The SHA-256 of each producer
manifest is:

    0036ec195ce67cfa0350fd4e55737c378aacd16287269b564124e4afe15e9b7f  SHA256SUMS
    55771fc01141bde97c0ec86823b7621c28b88ff175911547523b56d9802d2e52  invite/SHA256SUMS
    8a239b1f23c88b1c2aae63cbbc178acd38d3f30f4f32e72c0da0a46dc441e0c4  lifecycle/SHA256SUMS
    55b169b29fde809f5390455f602f39eff4e6597b34a10635ab862dd27b7ec3d8  remove/SHA256SUMS

The producer's README is outside the manifests and checked separately.

Desktop's room wire and action tests replay this set's lifecycle replies.
The `lifecycle/committed-*.json` samples cover writes applied by the shared
rooms hub and fresh join and leave requests rejected because the member was
already in the requested state. The earlier tags remain pinned: other tests
and scenes still use their read, watch and write examples, including records
with historical event IDs.

# Agent Coordination project removal

Copied byte for byte from `cortexkit/prefrontal`, `test-vectors/project-removal-v1/`,
tag `project-removal-v1.1` (tag object `07a7b2bf9b23e31877fa95cb0586da8a60df5fc1`),
commit `7bd4e8f6aa5370fa290ffb8523cc9dca93ef363a`. Entorhinal's set of the same
name and tag is `../project-removal-v1/`.
The SHA-256 of `SHA256SUMS` is
`06baa8db50c13ce87e717ab29547096c75eba2f2663555784a8cea76067a7313`.

The review and status samples come from independent stores. The completed
status covers two chats per group, not the one per group in `review.json`.

In the producer's README, `release_expect` is the runner's check that a
chat still matches the version reviewed. A runner without that check keeps
the chat. An operator-app route is a connection the daemon identifies as
coming from an Alfonso app.

Only the checksum test reads the `deleted-chats-*.json` samples.
The producer's README is outside the manifest and checked separately.

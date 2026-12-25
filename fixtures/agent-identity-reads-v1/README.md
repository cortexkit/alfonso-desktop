# Entorhinal identity and session vectors

Copied unchanged from entorhinal's `test-vectors/` at tag `agent-sessions-v1.3`
(commit `7013a92e1b5ffbd1dd4a9df50e5e114b5953a848`). Each file matches the
`SHA256SUMS` beside it in that tree:

    b28ebd11a1a03b214c2f64b8f779c634a9a8d5016773e7a8e2d06b27871db6be  agent-identity-reads-v1/fleet-identity.json
    dd41914934a9b85b35670a815bef17de84752d8da7d05a1bf8833f3edbd1996b  agent-sessions-v1/for-session.json
    b62878e6c91d98cc81ff0f993205edd4a88b5eaf49d649bab81feca02696203e  agent-sessions-v1/session-for-runner.json

Each file is an array of served records whose `reply` is the success body,
`{"result": ...}`, or a refusal. The values are invented by entorhinal's
authors. The app's tests decode the replies with the types it uses live.

`fleet-identity-hub.json` comes from entorhinal's tag `hub-samples-v1` (tag
object `31d31a7b25710e0a234a7f10cc1fe6e476cd9608`, commit
`63cf03302af2985810cbc10e822ddf3cc6bcae20`): `agent.fleet_identity` once a
computer reads from the hub. It matches that tree's `SHA256SUMS`:

    b8488866e2da3b58ddf4f6adc4ec4c24c4370de49f2fc1943eb344019432b29d  agent-identity-reads-v1/fleet-identity-hub.json

`avatar-read.json` comes from entorhinal's tag `agent-identity-reads-v1.3`
(tag object `4f8dc786`, commit `c1f8d0d9bd`): `agent.avatar_read`, whose
entries carry the avatar's `fingerprint`. It matches that tree's
`SHA256SUMS` (sha256 `d785e0ed…`):

    23dbaf8d6c25…  agent-identity-reads-v1/avatar-read.json

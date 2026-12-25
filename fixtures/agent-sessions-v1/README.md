# Entorhinal's session samples

Copied unchanged from entorhinal's `test-vectors/agent-sessions-v1/` at tag
`agent-sessions-v1.18` (commit `d81923a090525c80c98721bfb69e578ce7866221`).
See `PROVENANCE.md` for the annotated tag's identity.
They match the `SHA256SUMS` in that tree:

    dd41914934a9b85b35670a815bef17de84752d8da7d05a1bf8833f3edbd1996b  for-session.json
    32ec4b73a8571b8d534b76c4858d4d0190063c8343fe5aea5f2630e50a2c9544  session-for-harness.json
    b62878e6c91d98cc81ff0f993205edd4a88b5eaf49d649bab81feca02696203e  session-for-runner.json
    cb9931afebf82037605a860ec4133a67782b3a3ac61904469a3a0a97c03d10e4  where.json
    0b8fe82664439e2eb38e0816f900c08f7822bdfe29373a77579cfbbd080c6b63  where-sharing-off.json
    18bff155968f2841db33c54e82f158b4f7761285fad14faec48bc2900aeceefb  where-many-hub.json
    2be834f32cda321bc061854638e61475f3ce664d2eece8c12f52332fc228f1f1  where-many-hub-mixed.json
    c838ccb7b85a2923254dccde353909996be3b228f6fa9055c19026915b696830  where-many-hub-startup.json
    c3f6fa2eb08c8c1b9eabff7d444272c53f37ee11dd33e6ab9211dd230a3d6a58  where-moving-hub-source.json
    443f0b0a44621969c19049828aea322da6834cc71c65b7943e35863698e01343  where-moving-hub-receiver.json
    3fa915d8449a8314526d7961b11a9fd01920f8b911be64bc9d57d7435de08a8f  where-moving-hold-message.json
    d2597648a3618289a8aa819f338117827ae261213657677dc355f843b08cf160  where-archived.json
    f9a481e446dd06aa1e377b47a2191fe6099e69cd4e82ab2eca1970f7ee59ad53  where-many-archived.json

    bda136c8fd751a28a70d452f8cf4b48bf1700774fc5eeffde8abe39d96b38e08  node-self.json
    980cd6b43063981601f7b7e325d9108f120aa8e075df67355a2d1b93efb0af1e  sessions-watch.json
    b66bfdf777147335d40a7278c03b64d926cd8ffef9d97e7c2350167c238f5f50  sessions-open-roles.json
    ecea9fac9b3bf41437f77fbbe16b1a26c041170d3ede7fa7caf84a7f7330ffb7  sessions-watch-roles.json

Each file is a list of records from entorhinal's real handlers, each with its
request, its caller, and its reply or refusal. `agent.for_session` and
`agent.session_for_runner` name the Alfonso a session belongs to.
`agent.session_for_harness` returns a session's binding, whose `runner` names
the module hosting the session, or is `null` when none is recorded.

The `where` files answer where an Alfonso lives, by entorhinal's placement
claim: `status` is `unclaimed` for one no computer holds, and `held_here` or
`held_elsewhere` for one a computer holds, with that computer's `holder_name`
when it has a recorded name. `stale` marks an answer entorhinal hasn't
confirmed with the other computers, and `moving` names the other computer
while a move is under way. The `-hub` files are recorded on computers that
share the person's hub:

- `where-many-hub-mixed.json`: `agent.where_many`, which the app calls. One
  Alfonso held here, one held on a named computer, and an unknown id, which
  is left out.
- `where-archived.json` and `where-many-archived.json`: an Alfonso saved to
  an archive file. Its `status` is `archived`, it has an `archive_id` and no
  holder: no computer runs it until it is brought back. Since tag
  `agent-sessions-v1.18` it also has `archived_on`, the id of the computer
  that wrote the archive, and `archived_on_name`, that computer's name or
  `null`. That is where it was archived, not where its file is now: a file
  can be copied to another computer. The second file has it beside one
  Alfonso held here and one held elsewhere.
- `where-many-hub.json`: two Alfonsos held on computers with no recorded
  name, one of them by a record from before the hub.
- `where-many-hub-startup.json`: the answers in the seconds after entorhinal
  starts, all `stale`: before it knows its own computer's id, and then for an
  Alfonso it holds and one another computer holds.
- `where-moving-hub-source.json` and `where-moving-hub-receiver.json`: single
  `agent.where` reads with `moving`, one on each side of a move. `status` is
  `held_here` at the source and `held_elsewhere` at the receiver.
- `where-moving-hold-message.json`: a move that a module holds up. `moving`
  then has a `hold` with the module, its refusal code and, when the module
  gave one, its `message`. The app reads none of `hold`.

`where.json` is `agent.where` before entorhinal has read the hub: an Alfonso
with no claim, unconfirmed, and an unknown id's refusal.
`where-sharing-off.json` is the same read on a computer that has never shared
with another, where no claim is a confirmed answer.

`node-self.json` is `node.self`, this computer's name among the computers
that share an identity log: `display_name` is null while sharing is off or
before the computer is named.

`sessions-watch.json` records the served opening resync, a registered session
and its removal when ended, from an `agent.sessions_watch` with `open: true`.

`sessions-open-roles.json` and `sessions-watch-roles.json` are one Alfonso's
open sessions, read with `agent.sessions {open: true}` and followed with
`agent.sessions_watch`: a head session and a newer one opened for delegated
work, whose row says `role: "delegated"`. A head row has no `role` member.
Entorhinal lists the newest row first, so the delegated row comes before the
head; the app picks the home session by `role`, never by position. The watch
then ends the delegated session.

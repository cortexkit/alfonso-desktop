# Source

Repository: cortexkit/cerebellum (Browser and Computer Use),
`crates/cerebellum/tests/vectors/ability-access-v1/`.

- Tag: `ability-access-vectors-8` at commit `77a5b80fcb41eacce7ebe72ea40952666e0baeb1`
- sha256 of `SHA256SUMS`: `146e96f2a1e09333a8be0b0dc282f6418d82e0466e845ef534aa18650e2d1e2b`

Every file is copied byte for byte from that tag, except this note and
`ability_access_changed.json`, whose four Fonso ids are changed here. Its
line in `SHA256SUMS`, and so the sum of that list, differ from the tag's for
that reason; the sum here is
`ee3be20a9c98332e6e6f56ec30830461b7c025d303af97a919e2bf472ab20852`.
`shasum -a 256 -c SHA256SUMS` passes for all 66 files it lists; `README.md`
is Browser and Computer Use's own note beside them and is not in that list.
The desktop's `pin_checksums` test also checks the tagged `README.md`
and the manifest itself. Only this local note is outside those checks.

Over version 1, `ability_access.list` rows and `ability_access.choices`
replies carry the ability's `title`; list rows also carry its `version` and
`acts`, read from the package alone; and every `choices` section carries
`item_noun`. `calendar-use.reply.json` is a reply of the ability's own tool
(`events.list`), which this app doesn't read.

Over `ability-access-vectors-3`, the turn-on card's `card_picks` sections carry the same
`item_noun` as `choices` sections; the noun is display only and is not part
of `picks_digest`. The turn-on card's `title` is the ability's `title`.

The sixth set adds the two `management/list.unavailable*.reply.json`
responses. A withdrawn package version cannot run, but its saved grant
stays visible so the person can revoke it.

The eighth set includes operation names and namespaces in the list. The
management calls use the same ability IDs regardless of the namespace.

Read by the Abilities section of a Fonso's configuration page
(`crates/wire/src/wire/ability_access.rs`); `ability-turn-on.json` is the
in-conversation card the approval dialog draws with its picks.

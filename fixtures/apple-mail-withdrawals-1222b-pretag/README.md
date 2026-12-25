# Access taken away while Apple Mail still holds an email

What Browser and Computer Use (Cerebellum) says when a Fonso's access to
Apple Mail is turned off, or a rule for its emails is removed, while an email
or draft of that Fonso was already handed to Apple Mail: the change holds at
once, but nobody can say yet whether that one email still goes out. Recorded
from its real handlers with a stand-in for the Apple Mail call; Apple Mail
was never contacted.

These samples are **not tagged yet**. The four JSON files are copied byte for
byte from Cerebellum's set `apple-mail-v1-1222b`, where they matched the
producer's `SHA256SUMS` (whose own sha256 was
`bd06c538d1714e9ec2441794dc937a98b20d4003331362ec98e2b3ba947b27f9`). The set's
other files are not kept here, because this app doesn't read them, so the
`SHA256SUMS` beside this file is this repository's own and lists the four. When
Cerebellum tags the set it is vendored again from the tag under a tagged name,
and this folder is retired.

| File | What it shows | Read by |
| --- | --- | --- |
| `withdrawals-unconfirmed.json` | The answer while the email is open. The app reads the third entry, for `ability_access.revoke`. | `crates/wire/src/wire/ability_access/tests/unconfirmed.rs`, the tests of the ability's row, and the `persona-config-abilities-unconfirmed` picture |
| `withdrawal-list.json` | `ability_access.list` while the email is open, where the row has `withdrawal` and `message`, and after it, where it has neither. | `crates/core/src/panes/persona_config/abilities/tests/unconfirmed.rs` |
| `withdrawal-timed-out.json` | The answer when the Apple Mail call timed out, and the answer to the same request again. | the same file |
| `rule-removal-list.json` | `permissions.list` after a rule was removed: listed until its email is done, then gone. | `crates/core/src/panes/permissions/tests/save_unconfirmed.rs` |

`permissions.revoke`, `permissions.list` and `email_rules.add` are what
Approvals and the email rule form get from Cerebellum. For a removed rule
this app talks to Approvals, which passes `save_unconfirmed` on as its own
`pending` and `not_found` as `already_gone`
(`fixtures/permissions-save-unconfirmed-v1`).

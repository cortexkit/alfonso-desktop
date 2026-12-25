# A Fonso may make changes in Calendar, Contacts and Reminders

What Browser and Computer Use (Cerebellum) says on a computer where the
person can let a Fonso change items in Calendar, Contacts and Reminders, not
only read them: the list of abilities, the saves of the settings page, and the
permissions for the kinds of change always allowed in one place. Recorded from
its real handlers against isolated test stores. Every item in them is made up.

These samples are **not tagged yet**. The three JSON files are copied byte for
byte from Cerebellum's set `ability-changes-v1-1223d`, where they matched the
producer's `SHA256SUMS` (whose own sha256 was
`902304f5b276bb19ee7000468b7ccaf1642031b9c4a60d470640f8efc33a573e`). The set's
other files are not kept here, because this app doesn't read them, so the
`SHA256SUMS` beside this file is this repository's own and lists the three.
When Cerebellum tags the set it is vendored again from the tag under a tagged
name, and this folder is retired.

Each file is an array of samples. `case` says what the sample shows and is not
sent. A `confirmation` is the text the person was asked to confirm before the
reply; a save without one asked nobody.

| File | What it shows | Read by |
| --- | --- | --- |
| `settings-list.json` | `ability_access.list`: a computer that can't keep the permission, where the rows have no `changes`, and one that can, with changes off and on. | the readers' and the page's tests, and the `persona-config-changes-…` pictures |
| `settings-save.json` | `ability_access.grant`: each kind of save, the one that only saved the access, and the refusal an app gets that doesn't know of changes. | `crates/core/src/panes/persona_config/abilities/tests/changes.rs` and the page's tests |
| `permissions.json` | `permissions.list` and `permissions.revoke` for a kind of change that is always allowed. | the Permissions tests, and the `permission-changes…` pictures |

For the permissions this app talks to Approvals (Cingulate), which lists a
module's rows in that module's entry with its `incomplete`, passes a removal's
`message` on beside `revoked`, turns `save_unconfirmed` into its own `pending`,
`not_found` into `already_gone`, and the error `permissions_unavailable` into
`refused` with that code.

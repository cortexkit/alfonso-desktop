# Source

Repository: CortexKit/entorhinal, `test-vectors/projects-place-v1/`.

- Annotated tag: `projects-place-v1.14` (tag object
  `97ff98cb7f3fb3cea9f64403959b959d150af448`)
- Commit: `627bd6f824d9e7f4a6824a63654a18ac8b81f35d`
- SHA-256 of `SHA256SUMS`: `a4ac70e310528f80c74b29fd0844229f722c730e32887d7e1672c8897ac2f80f`

The folder keeps the name of the first tag. Tag `projects-place-v1.1` left the
six earlier JSON files byte for byte as they were and added
`create-workspace.json` and `field-notes.json`. Tag `projects-place-v1.2`
changed only `alfonso-writes.json`: `agent.set_avatar` from the app now has a
success and its refusals, where it had one refusal; its other records are byte
for byte as before.

Every file in this directory except this note is copied byte for byte from
that tag, and each JSON file was checked against the `SHA256SUMS` beside it.
`README.md` is Entorhinal's own and says which reply member each field of the
Projects & Workspaces place and of an Alfonso's details comes from.

The pack samples its README links to are pinned in `fixtures/memory-pack-v1`.

Tag `projects-place-v1.3` added the folder writes (`folder-writes.json`:
`enumerate`, `project.add_root`, `project.remove_root`)
and `shared-folder-removal.json`, and gave every `root_conflict` refusal
`detail.project_id` naming the project that owns the folder, including
`register-root-conflict` in `project-writes.json`.

Tag `projects-place-v1.4` changed only the words of the `operator_presence_unavailable`
refusal in `alfonso-writes.json`, `folder-writes.json` and `project-writes.json`
("The confirmation prompt got no answer or couldn't be shown."), because a
trusted desktop now adds and approves folders with no prompt. The app words
that refusal itself by its code, so nothing it shows changed.

Tag `projects-place-v1.5` changed only `list.json` and `field-notes.json`: their
embedded `context.project` replies gained a `project_pack` member, which the app
doesn't read.

The app's renaming, moving and clearing of a workspace's folder are built on
`project-writes.json` at this tag: `rename-project`, `rename-project-stale`,
`assign-move`, `assign-name-taken` and `clear-workspace-root`. These cases
are in every tag of this folder.

Between tags `projects-place-v1.5` and `projects-place-v1.7` the folder
gained projects with no folder:
`rootless-projects.json` (`register` with `roots: []`, the list row's
`rootless: true`, a head hired into such a project, and the
`project_rootless` refusal of every way of giving it a folder later),
`rootless-sharing.json` (the `peer_build_too_old` refusal while another
computer doesn't know such projects, and `project_id_occupied`) and
`rootless-default-pack.json` (a kind and a default pack set on one by its
id). `project-writes.json` changed too: `assign-null` now refuses with
`workspace_required` because the project has a live head, and the new
`unassign`, `unassign-noop` and `unassign-fleet-not-ready` cases clear a
project's workspace, which the app doesn't offer. `README.md` says the same
in Entorhinal's words; the other files are byte for byte as at
`projects-place-v1.5`.

The rootless samples of that tag register without a `projectId`, so
Entorhinal names the project. The app names its own `pj-` id, as it does
for a project with a folder, so that New Alfonso's one press can name the
project its hire goes into. Tag `projects-place-v1.8` added
`rootless-explicit-id.json`, which records that shape from the real
handler: a project with no folder made under a caller's `projectId` with a
`requestKey`, the same request replayed, a new key answered `noop: true`, a
rename under the same id, and a folder refused with `project_rootless`. The
app's register of a project with no folder matches its first case byte for
byte. The same tag added `register-project-id-prefix.json` (a `projectId`
that doesn't start with `pj-` is refused with
`reserved_project_id_namespace`; the app's ids always start with `pj-`) and
`avatar-version-refusal.json` (`agent.set_avatar` without `version` is
refused; the app always sends one), and changed `README.md` to say so. Its
other files are byte for byte as at `projects-place-v1.7`.

Tag `projects-place-v1.9` adds `rootless-sharing-unavailable.json`: the
service couldn't verify another computer's capabilities. That is a
temporary refusal, not evidence that the computer needs an update.

Tag `projects-place-v1.10` records a successful approval for a folder
outside Git in `project-writes.json`. `plain-folder-approval.json` also
shows refusals for a missing folder and a folder that lost its Git metadata.

`paired-folder-approval.json` records folder approvals from a paired device,
including the listing after a lost reply and refusals when a folder changed.
`approve-confirmed.json` adds the requests bound to a project folder's registration
or a workspace folder's file identity, with examples of both stale identities.
`paired-approval-prompts.json` shows how each prompt identifies the folder and
computer, including computers with identical names or no name.

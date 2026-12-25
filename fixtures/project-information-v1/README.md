# project-information-v1

Every agent row core serves to the apps can carry the agent's project as `project`. The apps use it to show the project's name and to turn issue and pull request references (`#123`, `owner/repo#123`) into links to the right repository. The rows that carry it:

- `fleet.status` full rows;
- `fleet.status_watch` resync, changed-row and partitioned rows;
- `agent.details`.

## Structure

```text
project?: {
  id: string,
  name?: string,
  roots?: string[],
  working_root?: string,
  repository?: { host: string, owner: string, name: string }
}
```

- **`project`** is absent when the agent belongs to a workspace rather than a project, or core doesn't know its project yet.
- **`id`** is Entorhinal's project id. It is always present when `project` is.
- **`name`** is the project's display name. It is absent when Entorhinal has none.
- **`roots`** lists the project's folders on this machine, sorted bytewise. The order means nothing: a project with several folders has no main one. It is absent when core knows no folder.
- **`working_root`** is the stored absolute start folder for the session. Core prefers the folder recorded for the current session, then the folder saved when the head was linked to its runner session. This field is absent if neither records a folder, even for single-root projects.
- **`repository`** is the repository the agent works in, read from the `origin` remote of its git checkout. It never carries credentials or a port.
  - Core reads it from the agent's own working folder. If that folder isn't known, it reads the project's folder, but only when the project has exactly one.
  - `owner` can contain `/` (for example a GitLab subgroup).
  - It is absent when there is no git checkout, no `origin` remote, or a remote that isn't an `https` or `ssh` repository address.

Every member except `id` is optional. Apps ignore members they don't know, since later versions may add some.

## Fleet join

The apps merge core's fleet row with Entorhinal's identity row by agent id:
- **Same project id on both rows:** merge the two project objects. Where both have a member, core's value wins. Members only one row has (such as Entorhinal's `canonicalRoot`) are kept.
- **Different project ids:** use core's project object whole.

## Samples

Each file holds one agent's `fleet` row, `details` reply and `watch` row, all captured from core's real handlers:

```text
github.json       GitHub remote; name, roots and repository
subgroup.json     GitLab remote with a subgroup owner (group/subgroup)
no-remote.json    git checkout without an origin remote: no repository
multi-root.json   two folders; the head is configured to start in the second
workspace.json    workspace agent: no project anywhere
id-only.json      project known by id only
SHA256SUMS
```

Root paths are normalized to `/projects/...` so the files are the same on every machine.

## Regeneration

```sh
UPDATE_PROJECT_INFORMATION_VECTORS=1 cargo nextest run --locked -p prefrontal-core-module \
  --lib --bins -E 'test(=phone_watch::tests::project_information_rows_carry_replica_and_workspace_omits_project)'
```

Regenerate on this machine, not a remote job: the test writes these tracked files and `SHA256SUMS`. Without the variable, the same test checks the files and checksums against the handlers' current output and fails on any difference.

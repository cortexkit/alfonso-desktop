# Restore run v1 samples

These are channel-0 JSON bodies for [`restore-run/v1`](../../docs/control-plane.md#restore-runs). They use invented computers, records, folders and builds. They are generated from the Rust wire types, not captured from a live restore. The `request`, `response`, `error` and `events` wrappers merely label frame bodies for the sample.

| Files | What they show |
| --- | --- |
| `begin-yes.json`, `begin-no.json`, `begin-plan-refused.json` | The byte-identified plan and a confirmed run, a declined question, or a refusal before a question. |
| `active.json`, `run.json`, `formats.json` | The active run id (or absence), the current step and confirmed plan a stopped program reads, and the installed data formats. |
| `steps.json`, `backup-and-prepared.json` | Every step shape, with the two special `place` steps; acknowledgements from Backup and Restore. |
| `hold-and-release.json` | Hold all, release one, and release all. |
| `end-and-resume.json` | Stop a run and continue the same confirmed plan. |
| `status-*.json` | A run making progress, one cut off, a refusal before changes, a stop after removing a computer, partial and expired restores with a held module, an undo under way, and a finished run with a to-do list. |
| `watch.json`, `todo.json` | Whole watch snapshots, to-do mutations and dismissing a run. |

On Linux, regenerate and review the diff with:

```sh
UPDATE_GOLDEN=1 cargo test -p subc-control --test restore_vectors restore_vectors_match_wire_types
```

Without `UPDATE_GOLDEN`, the test compares the recorded bytes and checksums.

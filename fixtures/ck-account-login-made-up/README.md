# `ck account login --pair --json` and `ck account status --json`, made up

These files were **not recorded**. They were written by hand on 23 December
2026 from the help of the two commands, which names every event, field and
refusal code. Recordings of the real `ck` get a folder of their own, named
after their tag; don't add them here.

The account ids, links, phrases, codes and messages are invented.

Each `.jsonl` file is the standard output of one whole run of
`ck account login --pair --json`, one object per line:

| File | How the run ends |
|---|---|
| `done.jsonl` | the person confirms in the browser |
| `done-resumed.jsonl` | the same, going on with an earlier request |
| `done-after-approval.jsonl` | another device in the account approves, after a code |
| `refused-<code>.jsonl` | refused with that code; one for each group of codes the app words differently |
| `refused-unknown-code.jsonl` | refused with a code the help doesn't name |
| `unknown-event.jsonl` | an event the help doesn't name, then done |
| `stopped.jsonl` | the program ends with neither `done` nor `refused` |

Each `.json` file is the standard output of `ck account status --json`. Its
exit code is part of the answer:

| File | Exit code |
|---|---|
| `status-not-in-an-account.json` | 0 |
| `status-in-an-account.json` | 0 |
| `status-account-deleted.json` | 5 |
| `status-removed.json` | 1 |
| `status-unreachable.json` | 1 |

There is no `SHA256SUMS`: these are nobody's recordings.

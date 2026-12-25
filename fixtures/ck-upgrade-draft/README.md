# `ck upgrade` as the app starts it: hand-written drafts

These two files were written by hand on 22 December 2026, before the program
had these answers. Recordings of the real `ck` replace them, in a folder of
their own named after its tag; don't add recordings here.

| File | What it stands for |
|---|---|
| `draft-dry-run.json` | `ck --json upgrade --dry-run`: the plan, before anything changes |
| `draft-run.jsonl` | `ck upgrade --stream --plan <digest> --backup`: one whole run (`ck.setup.event/v1`) |

`draft-run.jsonl` is Subconscious's draft unchanged. `draft-dry-run.json` has the
members of the later recordings (`ck-upgrade-run-v1-pretag`): `stays_off` and
`starts_again` in the plan name the parts, while `left_stopped` beside it holds
bare module ids, which the app doesn't show.

There is no `SHA256SUMS`: these are nobody's recordings.

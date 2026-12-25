# History past the cut of a moved session

Three `session.transcript_page` replies (`{"result": ...}`) for a session whose
history was cut when it moved to another harness (`harness` `opencode`). From the
cut on, messages carry `ordinal`; older messages before the cut are unnumbered
and are paged with `nextBeforeCursor` / `beforeCursor`:

- `01-oldest-numbered-page.json`: the numbered page just above the cut (63
  messages, ordinals 1 to 63 here). It names no older ordinal, only a
  `nextBeforeCursor`.
- `02-before-cursor-page-1.json` and `03-before-cursor-page-2.json`: the next two
  cursor pages back, 50 unnumbered messages each, oldest first, each naming a
  further cursor with no start reached.

Message text stands as `"redacted text"`, tool arguments as `{}`. Message times
are even one-minute steps from 2026-01-05T09:00:00Z in the original order, tool
and part ids are invented ids of the same shape in the original order, `outputBytes`
are rounded to hundreds, and ordinals start at 1. Cursor anchors carry those same
invented message ids. Tool names, models, roles and part types are unchanged.
The replies' form was recorded from Chat Views. Every letter in the texts was replaced by `x` (capitals by `X`) in this repository, so the checksums are ours.

`SHA256SUMS` is this repository's manifest of every file in this folder except itself, including this README, and `crates/core/tests/pin_checksums.rs` pins it.

# analytics-reads-v5

The 3 JSON frames, SHA256SUMS and publisher README were copied byte for byte
from `crates/astrocyte-module/test-vectors/analytics-reads-v5/` in Astrocyte at
tag `analytics-reads-v5`, commit `bc7a9eb42c76ae7b526720bf0ab31bcc7935cb4a`.
Every producer file was verified with `shasum -a 256 -c SHA256SUMS` before
adding this pin README. The manifest's own SHA-256 is
`567044071c434687da8eb1a2a218bf23a79d0e67f9fc8cbb5e5735d883ce7bf6`.
Astrocyte's original README is preserved as `ASTROCYTE-README.md`; the unchanged
manifest names it `README.md`. This pin README is local documentation, not part
of that manifest.

Version 5 adds to version 4 and replaces none of it, so `analytics-reads-v4`
stays pinned beside this set. The additions are synthetic real-handler
`spend.report` replies:

- `range-attribution-where` and `range-ends-today`: replies to
  `grain: "range"`, which returns one row for each group over the whole
  request instead of one for each day. A row's bucket is the request's edges
  widened to whole days, and every number in it equals the sum of the `day`
  rows for the same request.
- `reply-too-large`: the refusal a read gets when its reply would not fit in
  one frame, with the reply's size, the limit and the row count in `detail`.
  Before it existed such a read failed in transport, and the app could not
  tell it from a lost connection.

The request contract is in Astrocyte's `docs/module-surface.md` at the same tag.

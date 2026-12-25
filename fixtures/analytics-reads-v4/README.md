# analytics-reads-v4

The 34 JSON frames, SHA256SUMS and publisher README were copied byte for byte
from `crates/astrocyte-module/test-vectors/analytics-reads-v4/` in Astrocyte at
tag `analytics-reads-v4`, commit `e45b43ffac95504d020c437c7cfc2d065cc72fc6`.
Every producer file was verified with `shasum -a 256 -c SHA256SUMS` before
adding this pin README. The manifest's own SHA-256 is
`c4522050f833fe6d0074257c1322ec031b872300872eb4deb8ecb44c1ead69d8`.
Astrocyte's original README is preserved as `ASTROCYTE-README.md`; the unchanged
manifest names it `README.md`. This pin README is local documentation, not part
of that manifest.

These are synthetic real-handler `spend.report` replies: successes carry
`result`, and refusals carry `error` with a code and message. No requests are
recorded in the samples. The request contract is in Astrocyte's
`docs/module-surface.md` at the same tag.

The 20 non-attribution frames are byte-identical to version 3. Version 4 adds
attribution groupings, nullable keys, coverage counts and incompatible-pair
refusals; the `task` dimension still refuses grouping and filtering requests.
Coverage ignores attribution filters, so
its population can exceed the filtered report's event total. The core and pane
tests use this set in place of version 3.

# analytics-reads-v7

The 38 JSON frames, SHA256SUMS and publisher README were copied byte for byte
from `crates/astrocyte-module/test-vectors/analytics-reads-v7/` in Astrocyte at
tag `analytics-reads-v7`, commit `6d2b9554a7f950ca7160ebef9dcaa1d1e7d09344`.
Every producer file was verified with `shasum -a 256 -c SHA256SUMS` before
adding this pin README. The manifest's own SHA-256 is
`302d7ac7525bf8acb60d13ea1b941d8442ae67a1c9c84f277066f00eb6113e0b`.
Astrocyte's original README is preserved as `ASTROCYTE-README.md`; the unchanged
manifest names it `README.md`. This pin README is local documentation, not part
of that manifest.

Version 7 replaces version 6, which was pinned here before and is removed.
One frame differs: in `range-attribution-where`, a fee share (`deduced`) no
longer carries `by_rule_share`. Astrocyte used to assign part of a plan's fee
by a matching rule where no plan record existed, and that member said how
much. The rule is gone, so the member is gone, and this app no longer reads
it. The other 37 frames are the same bytes as in version 6.

Like version 6, this is a whole set: it holds the cases of version 4 and the
three of version 5 again, as Astrocyte serves them now, and the case version 6
added.

- `null-currency-deduced`: work that a subscription covered records no money,
  so its row has `currency: null` and `total_nanos: 0`. From version 6 on
  such a row carries `deduced`, its share of the plan's fee in USD, as a row
  with recorded USD does. Before, only the USD total carried that share, and a
  table that adds up rows showed less than the served total for the same
  period.

The tests still read the earlier cases from `analytics-reads-v4` and
`analytics-reads-v5`, which stay pinned beside this set until they are moved to
this one. Two cases are read from here so far: `null-currency-deduced` and
`range-attribution-where`.

The request contract is in Astrocyte's `docs/module-surface.md` at the same tag.

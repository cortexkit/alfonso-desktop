# analytics-reads-v8

`cases.json`, `README.md` and `SHA256SUMS` were copied byte for byte
from `crates/astrocyte-module/test-vectors/analytics-reads-v8/` in Astrocyte at
tag `analytics-reads-v8`, commit `c62beb918a221d054a93911e828bfe888345611b`.
The manifest's own SHA-256 is
`e2a15e6747d0229fd4e7217bc443c30dcc37295f888d1f81b69f626a46ba96b0`.

It holds the two cases that show `first_recorded_ms`, the time of the first
recorded call, which every `spend.report` reply carries from this version on.
The other replies stay in `analytics-reads-v7`.

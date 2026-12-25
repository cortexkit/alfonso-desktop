# Model Catalog replies with peak-hour prices (pre-tag)

`served-payloads.json` is Model Catalog's (Fusiform's) recorded tool calls from
its build `62368b98`, which adds peak-hour prices, copied before the producer
tagged it. The evidence texts are shortened here and omit measurement times
and sign-ins; every other value is the producer's.
It has no checksum manifest. The SHA-256 of the copy here is:

    2be7e5cf50b6a90f6e5424bc2456b09b72fecbc3805cb8d352ec51ebee96f536  served-payloads.json

The desktop's `pin_checksums` test pins the file to that digest. When the
producer tags this build, the file is vendored again from the tag under a
tagged name and this folder is retired.

What the build adds, in the cases named `time windows: …` (and in
`apikey deepseek — cache-write fill`):

- `rate.<role>.window.peak` facts beside each priced token rate, the price
  inside the provider's peak hours. The plain `rate.<role>` stays the price
  outside them.
- A top-level `time_windows` list on `catalog.get` and `catalog.history`:
  each entry names a provider, the window, optionally the models it covers,
  a multiplier, UTC weekly spans, dated exceptions, when it took effect and
  when it ends, and its source.
- A `catalog.history` source value `time_window` on served eras that come
  from a window.

Read by `crates/wire/src/wire/catalog/time_windows_tests.rs`, which replays
every case through each of the app's readers of Model Catalog replies.

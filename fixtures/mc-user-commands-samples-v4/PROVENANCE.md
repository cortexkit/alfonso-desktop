# Magic Context's user-command samples, version 4

Copied byte for byte from magic-context, tag `mc-user-commands-samples-v4`
(commit `17e3f3dc1ff07debd012126d919f3ebd43144fac`), directory
`crates/mc-module/testdata/mc-user-commands-samples-v4/`. `README.md` is the
producer's own.

SHA-256 of the producer's `SHA256SUMS`: `e27ae6a2c95d50bd2ec86ef6dd7d4f5dac72dca257d0eea34b6ad122e883554b`.
Every sample's checksum was verified with `shasum -a 256 -c SHA256SUMS`.

The JSON files contain Magic Context's reply bodies only, not request
recordings. Core tests decode those bodies and separately compare Desktop's
Occipital request bytes against generated expectations using the v4 argument
shapes. Desktop reads command declarations through Occipital's `commands.list`;
it does not call Magic Context's `commands.describe` directly.

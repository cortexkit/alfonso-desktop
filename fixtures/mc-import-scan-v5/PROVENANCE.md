# A scan that names the old projects a chat was in

Magic Context's own recording, its set `mc-import-scan-v5`
(`crates/mc-module/testdata/mc-import-scan-v5/` in `cortexkit/magic-context`),
copied before it was tagged. It adds one member on a chat to
`mc-import-scan-v4`. `SHA256SUMS`, the reply and `README.md` are the
producer's, byte for byte.

- sha256 of `SHA256SUMS`: `0d24aa2957817c96608f874b723c0bda8cdd85fc905ba26f9fe06816f7752edf`
- sha256 of the producer's `README.md`, which `SHA256SUMS` doesn't list:
  `680876479249692957f35f1455aef6a91cd95252222915813017ae66f7482536`

Read by `crates/wire/src/wire/mc_import/tests.rs`.

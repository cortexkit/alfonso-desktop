# phone-session-send-now-v1 provenance

Copied byte for byte from Occipital tag `phone-session-send-now-v1`, commit
`427426a0516e4c1efc49918f440e2658a3b17dd1`, directory
`crates/occipital-app-reader/test-vectors/phone-session-send-now-v1/`.
`shasum -a 256 -c SHA256SUMS` verifies every file; `SHA256SUMS` itself is
`2aaba40b995c42d7b90d6ac8cf874a1c12e5b36fdf717f5165f31649746913f6`.

They show when a chat's `sender` carries `promote: true`, which offers
"Send now" (see `phone-reader-promote-v1`): only where the runner declares
`send_promote` and the grant includes `steer`. Otherwise it is absent.

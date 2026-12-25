# A callout that shows while it streams

This example comes from `cortexkit/occipital`, `crates/occipital-ffi/vectors/ffi/`,
at tag `occipital-ffi-vectors-v34`, commit
`bf758237be23e90ab0fc77280d64adacc387af76` (the commit that published
`cortexkit-occipital-lang` 0.1.25). Its digest in `pin_checksums.rs` matches the
producer's `SHA256SUMS` (SHA-256
`4df0eb54f4444893676fbef37c7cc5bf9a96e1fbac15d3913419d4461d398834`).

`reply-open-callout-streamed.json` streams a reply holding a callout one byte at
a time. Once the callout's opening tag's line ends, each picture holds it as a
component with `"open":true` and its body so far, under the same `key` until
its closing tag's line ends, when it has `"open":false`. The finished reply
carries neither mark.

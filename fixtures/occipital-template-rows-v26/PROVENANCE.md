# Chat Views template example: more page parts

`template-call-page-more-parts.json` from `crates/occipital-ffi/vectors/ffi/`
at `occipital-ffi-vectors-v26`, commit
`5f30b3953fdf2d300f31d942276af3fd38801003` of `cortexkit/occipital`, copied
unchanged. Its SHA-256 is
`ca542a2baef2c59b0d101327ee4159e78d099974f545c2b384d21a983d40f801`, the value
the producer manifest lists for it (manifest SHA-256
`2b635563fb49629fed20995f507536a6354ad9a635922028d9171cc8cf80c0bd`).

Of the 22 files pinned from v25 in `occipital-template-rows-v25`, only this
one changed at v26: its `Facts` now also holds a list, a yes or no, a size in
bytes, a count and an empty value. The v25 files stay as they are; the core
tests read this file beside them and check its digest themselves.

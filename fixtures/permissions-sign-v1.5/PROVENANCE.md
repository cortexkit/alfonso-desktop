# Confirm and Allow again on the Permissions page

Copied byte for byte from Approvals' (the module `cingulate`) recordings at the tag
`permissions-sign-v1.5` (commit `3d8b7e7c`). They come from the real handler, recorded for a paired
phone. Against the tag `permissions-sign-v1.4` (commit `bcfc7d15`) only `refusals.json`
differs: taking back a "Don't allow" whose device has a clock that is ahead is refused
with `dated_ahead` and the moment from which it goes. The producer's `SHA256SUMS`
(SHA-256 `af0eb6ee4a89977105fb9ce0a31edbd1abd9db5a91c67e72980e454a4a500b4d`) covers the README
and every JSON recording. The desktop check pins the manifest.

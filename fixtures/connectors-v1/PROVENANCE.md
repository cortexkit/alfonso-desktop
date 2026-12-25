# Connector samples

Copied byte for byte from the `claustrum` repository at the tag `connectors-v1.5`
(commit `f4313a9f54edc8e77447132689c0a5dc29d147b0`), under `crates/credentials-module/tests/vectors/connectors-v1/`. Tag v1.1 added `fusiform_provider_id` to
API-key and subscription-login rows and their copies; v1.2 adds `groups`, the
vault groups a row belongs to, sorted (`[]` when none). Later tags add the
refusals an untrusted caller gets (`*.refused.unstamped.json`), a gateway row
(`gateway.json`), and v1.5 a gateway row's `category` and its `gateway` member:
name, vendor, address, the header its key goes in and the other header names,
never their values (`gateway.metadata.json`).

The upstream `SHA256SUMS` has SHA-256 digest
`c10bd43b6bb8a68c64fd4ad97d86f443cfcc76e45b28df8dd20d4a046639f767`.
Run `sha256sum -c SHA256SUMS` from this directory to check the vectors.

# CortexKit's first list of signing keys

The signed list that CortexKit publishes, as
`https://rdv.cortexkit.io/.well-known/cortexkit-keys.json` served it on
26 December 2026. It holds public keys only. It is byte-for-byte the signed
list in `cortexkit/subconscious` at `subc-core-v0.25.55`, file
`crates/subc-core/src/setup/key_list/fleet-root-1.json`. The app checks it
against its built-in root before use. A newer verified list from the service
takes precedence without replacing this file.

# The local server adapter's settings entries and their digests

Requests and replies of `mcp-stdio-adapter` 0.9.0, the program that runs this computer's local MCP
servers, recorded from its own handler by Subconscious. They come from `vectors/mcp-server-entry-v1/`
at Subconscious commit `e3bfb17f2c0b8b0f53253b5690dd16e4ed373ca4`, which is the tag
`mcp-server-entry-v1-v1.3`. The bytes and `SHA256SUMS` are theirs; the README there describes every
file.

The app sends none of these requests: only Service Connections may. It uses the replies to
`mcp.server_entry` to check its own `server_digest`
(`crates/wire/src/wire/connections/add_mcp.rs`), which names the settings entry a person reviewed
when they install the server:

- `no-cwd.json`: an entry with no working folder, no arguments and no variables.
- `credential-ref.json`: an argument, and a variable whose value is a key in the vault.
- `plain-value.json`: a working folder, and a variable with a plain value.

In each, `server_digest` is the lowercase SHA-256 of the RFC 8785 JSON of `entry` alone. `entry` holds
`command`, `args`, `env` and, when it is set, `cwd`. The sandbox and its folders are not in it.
`server-list.json` gives the same digests for the same entries.

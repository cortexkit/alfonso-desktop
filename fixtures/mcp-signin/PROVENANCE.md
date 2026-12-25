# Source

`login-providers.gateway.json` is the vault's `login.providers` reply, copied
unchanged from `cortexkit/claustrum` at tag `list-scoped-mcp-v1`, commit
`0dfa07935eeb48da14b28f0b8bb81571a0a0c295`, in
`crates/credentials-module/tests/vectors/vault-access-approval-vectors-v1/`.
The MCP server entry requires a server address. The older provider lists
test vaults that don't send this field.

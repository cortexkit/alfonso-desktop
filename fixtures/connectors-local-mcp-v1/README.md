# The local server adapter's `connectors.list` and `connectors.watch`

The replies `mcp-stdio-adapter` writes for its own list of local MCP servers, recorded by its own
handler. They come from `vectors/connectors-local-mcp-v1/` at the Subconscious tag
`connectors-local-mcp-v1-v1.0`, commit `f9f3ec2df7cd5f4f43744c6e7d7673f18c2bb7df`. The bytes and
`SHA256SUMS` are theirs; the README there describes every file.

- `list.json`: four servers (running, ready, disabled, and refused because its working folder is
  outside its folders), with every sandbox choice available.
- `list-windows.json`: a computer that offers no sandbox. A server saved with a limited choice shows
  that choice there and is `refused` with `access_unavailable`.
- `list-no-servers.json`: no servers, and both limited choices missing a helper program.
- `list-request.json`, `list-request-method.json`: the two accepted request forms.
- `watch-request.json`, `watch-notice.json`: the watch and one of its notices.
- `caller-refused.json`: the refusal for a caller that isn't an app.

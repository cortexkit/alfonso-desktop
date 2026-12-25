# Cingulate's federated holder vectors

Copied unchanged from cingulate's `test-vectors/permissions-v1/` at tag
`permissions-federated-v1` (tag object `545a7db754128e1d215cae652e98d7a9977a4a44`,
commit `dc7a9821ccc30a228af3b02d34f904d5742a9a14`). They match the `SHA256SUMS`
beside them in that tree:

    749b8da417ea8ac907b755eecadfcccd3ba10a731a4b32fd399a96f16ea7dbf9  federated-holders-agent-filtered.json
    0594850ca862c51776f6158150f5119e4be82e4f3aaf37f1deb8a15817a9a6a6  federated-holders.json
    7bbe25b82923a20f767a53876a558f78b23e57d09769d66ead90af3ef3380f31  federated-provider-liveness-unavailable.json
    a96ced4684aad5f4c790010ad9e09b1c1a75f2272018883a889bf2e1146dd21f  federated-revoke.json

Each holds a request and its reply without the `{"result": ...}` around it
on the wire. `federated-holders` lists grants held by programs on a paired
computer: an agent, a worker acting for an agent, a worker, a flow version,
any program, and everything on that computer, each named by the
permissions module. `federated-revoke` revokes the first. The other two (a
list filtered to one agent, and a module that couldn't be reached) are kept
with them; this app's tests don't use them.

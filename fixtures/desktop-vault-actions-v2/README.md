# Desktop vault action samples v2

`desktop-vault-removal.json` adds three `operator.op` / `admin.remove` replies:
confirmation and removal, a person's decline, and unavailable operator presence.
Each reply records its frame kind and body. `SHA256SUMS` pins the JSON file.
All other samples remain in the unchanged `desktop-vault-actions-v1` set.

Regenerate through the handlers:

```sh
CK_EMIT_SECRET_VECTORS=1 cargo test --locked -p credentials-module --features test-support --bin ck-claustrum desktop_vault_removal_samples_are_producer_generated_and_pinned
```

The `desktop-vault-actions-samples-v2` tag records these samples at vault build
`35aeaae1`. The last claustrum commit to change this directory was
`7c6e046b38ecdec3da56fb7ff8d33fb817e6b8a6`.

SHA-256 of `SHA256SUMS`:
`9188277932d970c0f6f150514c741ffd12a3ee06e7a28452612ba103aa465c5e`.

# Permission setup, v1

`permission_setup.jsonl` holds one example line of each message of
Subconscious's permission setup: the four operations and the watch on channel 0
(`permission.setup_show`, `_withdraw`, `_watch`, `_inventory`, `_resolve`), each
request followed by its reply or snapshot, and `permission.status`, which a
module answers on its management route, with its reply in the last line. The
values are made up.

| Line | What it is |
| --- | --- |
| 1, 2 | A program asks for the hint, and the reply |
| 3, 4 | It withdraws the request, and the reply |
| 5, 6 | The app opens the watch, and one full snapshot |
| 7, 8 | The app asks for the inventory, and the reply |
| 9, 10 | The app resolves one row, and the reply |
| 11, 12 | The app asks a module for its rows' states, and the reply |

Source: `cortexkit/subconscious`, commit
`f9f3ec2df7cd5f4f43744c6e7d7673f18c2bb7df`,
`crates/subc-control/tests/golden/permission_setup.jsonl`, copied byte for byte
from the published crate `subc-control` 0.52.7, which was made from that commit.
The producer publishes no checksum list for it. SHA-256:

```
c43b5dc53f1bb320828603ece1371cee084479d6dd16f9b9e49f8bce34a9e784  permission_setup.jsonl
```

The producer's own test compares every line byte for byte with what its types
write. Never edit the file here; copy a newer one.

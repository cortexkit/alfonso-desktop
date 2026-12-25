# Entorhinal's retired catalog operations

Copied unchanged from entorhinal's `test-vectors/catalog-retired-v1/` at the
tag `catalog-retired-v1` (tag object
`cd7a1f0f425821ff1b147ad37ab77f09d0b08dc2`, commit
`26eb49edfa57998050003ecbc6e757cdfbe99f52`). sha256 of `SHA256SUMS`:
`16e500061561bc669af739634b740aa8fe793a20853c08a0994c28922d58ecfc`;
`served.json` checks against it. `README.md` is entorhinal's own description.

Each record is a refusal of a per-Alfonso operation Entorhinal retired:
`code: "operation_retired"`, with the operation that replaces it in
`detail.replacement` (null when none does). The `reply` is the refusal itself,
not wrapped in `result`. The app sends none of these operations; it reads the
refusal into plain words in case an older path reaches one.

# Entorhinal's catalog removal samples

Copied unchanged from entorhinal's `test-vectors/catalog-remove-v1/` at the
tag `card-plain-names-v1` (tag object `1a2a8bbf20ad69f47aa56ed3a05e409f1e4e71e1`,
commit `564a3b869ad801aaffd2b6e091ccf77d8bd58121`).
SHA-256 of `SHA256SUMS`: `df09ff6894527bd589c1ada047a322846187a56c245df546abe4260fb1d76582`.
Every listed JSON file matches. The producer's `README.md` is not listed.

The app makes two of these calls, both on the direct route:
`catalog.remove_from_all_preview {package}` (the uses it will detach, sorted,
the projects that go back to their kind's default pack, and the plan's digest,
or `package_in_use` naming a use that can't be detached, such as a kind whose
default the pack is) and `catalog.remove_from_all {package, plan_digest,
request_key}` (removed, or `operator_approval_stale` when a use was reported
after the preview, or `peer_build_too_old`). The `catalog.install_target_set`
cases in `project-resets.json` install a memory pack, which the app doesn't
send from here.

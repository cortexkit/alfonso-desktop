# Entorhinal's catalog use samples, v1.1

Copied unchanged from entorhinal's `test-vectors/catalog-use-v1/` at the tag
`catalog-use-v1.1` (tag object `d502170ad6fe868c3ef6330fc192dab698befbc6`,
commit `22b0e945734906aa26fda443b67c2445f7e66299`).
sha256 of `SHA256SUMS`: `76fd3c07562a9bfc2020d970666b4de12f39a6043ac4ed8f8be09bbdde97c6ff`;
every file checks against it. `README.md` is entorhinal's own description.

The app makes only one of these calls: `catalog.used_by {package}` on the
direct route (the `read-from-peer` and `plexus-remote-used-by` cases), which
answers `{package, users: [{user: {kind, id}, owner, detach}]}` sorted by user
kind, user id and owner. The `catalog.use_set`, `use_clear` and `use_sync`
cases are the modules' own reports of what they use, on reserved routes the
app never takes.

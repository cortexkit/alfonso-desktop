# Entorhinal's catalog update samples

Copied unchanged from entorhinal's `test-vectors/catalog-update-v1/` at the
tag `card-plain-names-v1` (tag object `1a2a8bbf20ad69f47aa56ed3a05e409f1e4e71e1`,
commit `564a3b869ad801aaffd2b6e091ccf77d8bd58121`).
SHA-256 of `SHA256SUMS`: `70db337502c456e176350693d4b4892e9ea83cfcbe3e2d90d0a9f08496c3b0ff`.
Every listed file matches, including the producer's `README.md`.

All cases are on the direct route, the app's. `catalog.update_preview
{package, version}` answers the file diff Entorhinal made from the archives
this computer verified (`preview`, and `truncated` past the 1 MiB reply cap) or
refuses with `diff_too_large`. `catalog.install_target_set {request_key,
update: {name, version}}` answers the update review (`review`); the same call
with `approve: {review_digest}` is refused with `review_changed` when the
review moved (`review-changed`), and an update whose new version leaves out a
dependency still in use is refused with `package_in_use`
(`leaving-dependency-in-use`). `golden-diff.json` is Entorhinal's hand-written
specification of the diff's shape. `served.json` is over 1 MiB because the
`truncated` case has to be.

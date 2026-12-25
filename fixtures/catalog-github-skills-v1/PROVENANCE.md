# Source

Repository: CortexKit/entorhinal, `test-vectors/catalog-github-skills-v1/`.

- Tag: `catalog-github-skills-v1`
- Commit: `faba5cf2151f6968fdd497737245d4f6bf8dde70`
- SHA-256 of `SHA256SUMS`: `319b241d994d0e22efd9ee08b535ffbf26f14e542fffaca70e0a0aaed44a3551`

Every file in this directory except this note is copied byte for byte from that
tag, and each JSON file was checked against the `SHA256SUMS` beside it.
`README.md` is Entorhinal's own.

The app reads the `installed` case of `install.json`: a `catalog.installed`
reply whose one row is a skill pinned from GitHub. Such a row names the skill
`github:<owner>/<repo>#<skill>`, gives the full commit as its `version`, and
carries `source: "github"`, `repository`, `skill` and `content_sha256` on the
row itself. It has no `publisher`, because no publisher key signs it.

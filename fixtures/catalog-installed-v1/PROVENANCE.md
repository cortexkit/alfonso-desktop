# Source

Repository: CortexKit/entorhinal, `test-vectors/catalog-installed-v1/`.

- Tag: `catalog-installed-v1.10`
- Commit: `5e00787775cef150be0ae5894ba5c4698ddd1a88`
- SHA-256 of `SHA256SUMS`: `c2da1643b8160a8db6ac595fce4da8080ee5916b4472afbe78882ddb7d12d8f0`

Every file in this directory except this note is copied byte for byte from
that tag. Every file listed in `SHA256SUMS` was checked against it.
`README.md` is Entorhinal's own. `publisher.first_party` is present only when
Entorhinal holds the certification fact for that exact package; when it is
absent, the package is not from CortexKit.

Since v1.1 the list is the fleet's install, with no per-Alfonso pins:
`used_by` names the Alfonsos, the projects and the computers (`computer`, a
computer's id) that use each package. `mixed.json` has a flow two Alfonsos
use, a base memory pack a computer uses and a project memory pack two
projects use; `r4.json` is the same list with the flow certified as
CortexKit's own.

In v1.2 `readiness.json` distinguishes the version the fleet selected from
the version ready on this computer. Both can occur under one package name.
`watch.json` records notices to read `catalog.installed` again. The notices
do not include any packages.

`memory-profiles.json` distinguishes the exact version's verified profile
from a package whose manifest is unavailable. A newer manifest does not
describe the version that was selected.

`update-available.json` records per-package offers and the watch that tells the
app to read them again. `update-check.json` distinguishes a completed check with
no offers from a check that missed one or more packages.

`github-row.json` records a flat GitHub skill row beside two signed packages.
The GitHub row has a full commit as its version and no publisher.

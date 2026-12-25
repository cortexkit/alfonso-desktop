# Basal's flow and package card requests

Copied unchanged from basal's `test-vectors/basal-flow-install-cards-v1/` at
the tag `basal-flow-install-cards-v1.6` (tag object
`840036a7ef029c9356cfa2906682da1882f97b3d`, commit
`09ea5bb290e974f25a6b706b8db60e3ee081c781`). The seven JSON files match the
folder's `SHA256SUMS`, copied here, whose own sha256 is
`0d282ed53ebfc05c1ada76b53e22b7ea53913c9822229b5290bdd8830a43a4e4`. Basal's own
README is `BASAL-README.md`.

The six earlier tags are not pinned. Up to v1.4 only `flow-secrets.json`
differed between them, and in each of the first four it held something no
real card holds: the methods inside each rule (v1); a version 3 statement
with a single fixed host, which the vault always writes in the simple form
(v1.1); and a card whose two statements named different asking computers
(v1.3; v1.2 was a step on the way). Since v1.4 its two statements are
version 1: the simple form, for a flow on the vault's own computer, which is
what basal files. v1.5 changes one fact on the four cards an agent filed:
`Author` is the agent's name ("Sample Agent (verified)"), where the earlier
tags held its id. Basal files the name, and the id only for an agent the
registry has no name for. v1.6 changes wording only, in every file: a flow the
person installs themselves has `Author` "You" (it was "operator"); no card
holds the "Dry run tokens" fact, which was always zero; and the package's card
is titled "New template", with its schedule worded "on an interval each agent
sets" where the manifest's placeholder stood.

Each file is one request basal sends to Cingulate to file an approval card
(`consent.request`), captured from basal's own filing code: a new flow from an
agent, an update with a comparison, a flow that needs two secrets, a package,
a pending flow filed again after basal took flow approvals over from
Prefrontal, an install by the person, and the longest explanation basal accepts.

**These are requests, not what this app reads.** This app reads the card as
Cingulate serves it, with other top-level names (`flowInstall`, `expiresAtMs`,
`subject`, `requesterName`). Only the install body passes through unchanged:
Cingulate serves a request's `flow_install` as the card's `flowInstall`. So
the tests here check that part alone: the body's flow identity and its two
version 1 vault statements read with this app's strict reader, and a body without
secrets is not taken for a vault card. What a served card of each kind looks
like to this app is pinned separately, from Cingulate's own samples.

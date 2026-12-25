# Entorhinal's computer install target samples

Copied unchanged from entorhinal's `test-vectors/catalog-install-target-v1/`
at the tag `catalog-install-target-v1.6` (tag object
`70a4f7ba789dafc4f84aff4f305f87e12d70a555`, commit
`2c8d0af18f661c8d9ece05544e45fa4397d6f46c`). SHA-256 of `SHA256SUMS`:
`8ae8c785f9e0a4bf3cf2e561bcf95a2dee898e3f7cbe5339c0161c00cb3bf993`.
Every listed file matches, including the producer's `README.md`.

`connect-ref-resource.json` includes two MCP connections on the same host
and a Notion connection. The full address distinguishes the two MCP logins.

The app makes one of these calls, on the direct route: `catalog.install_target_set
{request_key, add: [{name, version}]}` when the person presses Install on a
skill, flow, persona or compatible ability in the Catalog, and the same request with
`approve: {review_digest}` when the person presses Install in the review it
answered. `reviews.json` holds a review (`review-picks`), the refusal that
carries the review that changed (`review-changed`), a refused pick
(`pick-invalid`) and the answer to an approval (`approve-installed`:
`{generation, noop, pin_digest}`). In `served.json`, `not-a-computer-kind` is
how Entorhinal 0.1.128 refuses a skill as a direct install
(`kind_not_allowed`), and `prompt-declined`, `prompt-unavailable` and
`prompt-accepted` are the computer's check declined, unavailable and passed.
The app sends no `remove` (Entorhinal reads a missing one as empty) and no
`selections`.

In `ability-review.json`, only `initial` uses the pinned version the app
requests. The unpinned cases exercise the reply reader when the reviewed
sites change. The final generation read belongs to Browser and Computer Use.

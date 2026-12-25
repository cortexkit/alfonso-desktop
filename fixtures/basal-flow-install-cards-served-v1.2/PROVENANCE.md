# Provenance

These samples were copied byte for byte from Cingulate's annotated tag
`consent-plain-names-v1` (tag object
`175afba3683452932be487e1057101b32a447308`, commit
`4647a01bad585dbe5b04955dd2308223466bc2c5`), folder
`test-vectors/basal-flow-install-cards-served-v1.2/`. All 24 files match the
folder's `SHA256SUMS`, copied here, whose own sha256 is
`32acd8145416b03d84867c1ca00cb8417c1f782cd2ff9d783b50c8a61261c3f4`.
`README.md` is Cingulate's own and is one of the 24, so it is kept under its
name.

They are the approval cards Cingulate serves for the seven requests basal
(the flow runner) files for a flow or a package: the requests pinned in
`../basal-flow-install-cards-v1.6/`.

Cingulate tagged this set twice before, and neither earlier tag is pinned:

- `basal-flow-install-cards-served-v1`, the first, held a card with secrets
  whose two version 3 vault statements each named one fixed host. The vault
  never writes that (one fixed host is always the simple form), and this
  app's reader refuses it. Its agent cards also named the author by the
  agent's id, where basal files the agent's name.
- `basal-flow-install-cards-served-v1.1`, the second, fixed both and was
  pinned here until this set replaced it. Its cards read the same as these
  except for wording basal has since changed: a flow the person installs
  themselves said `Author` "operator" and now says "You"; every card held
  a "Dry run tokens" fact, always zero, and none does now; and the
  package's card was titled "New flow" with its schedule shown as the
  manifest's placeholder, and is now titled "New template" with the
  schedule worded "on an interval each agent sets".

What this app reads from the set:

- `desktop-list-pending.json`: the page this app's own list call gets on the
  plain local connection, with the three features it declares. All seven
  cards are on it, the one with secrets included. A test decodes every card
  on it with the app's reader.
- `*-desktop-get.json`: the same six cards without secrets, read one at a
  time. This app never reads a pending card that way; the test only checks
  that each equals its row on the page.
- `flow-secrets-desktop-get-refusal.json`: what a release build's local
  connection answers for the card with secrets. A release build of Approvals
  shows that card only to an app whose approvals are signed, and CortexKit
  treats a development build of this app as Alfonso only once it is trusted
  with `ck app trust`.

The phone's files and the requests are not read by any test here. They are
kept so the copy verifies whole against `SHA256SUMS`.

Two members of a served card are not read by this app at all: `source` (the
flow's script) and `dryRunText` (what a dry run found). The reader passes
over them, so a card shows neither.

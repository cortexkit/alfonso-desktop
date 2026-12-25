# Basal's install card requests with a model spend cap

Copied unchanged from basal's `test-vectors/basal-flow-install-cards-v1.7/` at
the tag `basal-flow-install-cards-v1.7` (a plain tag on commit
`762ab46b467b7cb5a43fcc05300cc57ebe05963d`, basal's `main`). The two JSON files
match the folder's `SHA256SUMS`, copied here, whose own sha256 is
`d07b7feb0809ab5e65a7897a807037eff32f4e523747d5337442ad0e03953c6e`.
Basal's own README is `BASAL-README.md`.

This set does not replace `basal-flow-install-cards-v1.6`: it holds two more
requests in the same form, and the seven of v1.6 stay pinned beside it.

Each file is one request basal sends to Cingulate to file an install card for
a flow whose manifest caps what one run may spend on models ($0.05 here). The
cap shows in two places:

- a fact row, `{"label": "Model spend", "value": "up to $0.05 per run"}`,
  beside the other facts;
- a number in the install body, `flow_install.model_cost_nanousd` (whole
  nanodollars, rounded up: 50000000).

`model-spend-with-presence.json` also sets `require_presence`, which asks
Cingulate to check that the person is there when they approve.

**These are requests, not what this app reads.** This app reads the card as
Cingulate serves it. Cingulate serves a request's `facts` and its
`flow_install` (as `flowInstall`) unchanged, so the test puts those two parts
on a card Cingulate served for another flow (from
`basal-flow-install-cards-served-v1.2`) and checks that the card still reads
whole, shows the fact, and is not taken for a vault card. This app draws the
fact row as served and does not use the number.

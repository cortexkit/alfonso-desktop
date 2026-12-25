# Routing settings page, draft sample bodies 3

Synthetic. Model names are real; accounts, quota and job counts are invented. Written by hand for cases that the
samples recorded from AI Model Routing (`test-vectors/route-settings-page-v1` in the `cortexkit/striatum` repository)
don't have. Bodies are the `result` of a reply, or the error body.

- `page`: as saved. Quick lookups has no jobs; `example/new-model` has no score; one order entry has no sign-in and one is retired; `example.untitled` has no title.
- `page-change`: second click of a draft. The scale is already set; the click stops GPT-6.1 Terra for Delegated work.
- `simulate`, `simulate-out-of-quota`: a normal pick, and nothing left when the Claude plan is taken away.
- `page-withdrawn`: the catalog was withdrawn. `stale`, `invalid-change`: refusals.

Change from draft 1: `notices` on the page.
Change from draft 2: `head` has a title, every model named in an order has a row in `models`, and one of them has no name.

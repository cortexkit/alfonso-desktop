# route.head_choices v1

Copied unchanged from striatum's `test-vectors/route-head-choices-v1/`, tag
`route-head-choices-vectors-v1.5` (commit `54c47928a404`). The ten v1.3 pairs
remain byte-identical. Every JSON file matches the
set's `SHA256SUMS`, copied beside it, whose own sha256 is:

    e0122445e74ee838486dfb27760267b20af73f6e86a4f5542777c028c774972c  route-head-choices-v1/SHA256SUMS

Each file is a request and the reply or refusal routing's real handler gave it, under
routing's live handler: `billing` is `subscription` or `per_token`. Replies
carry a `result` envelope; the `refusal` in a refusal pair has `code`, `message`
and `detail` directly. The file
`pin-only-pay-per-token.json` keeps its name from the earlier tag, but its
billing is now `per_token`. `unknown-runner.json` and `non-starting-runner.json`
answer with an empty `models` list: a runner routing doesn't know, and one that
can't start sessions. `harness-narrowed.json` selects `claude-code`, so only
Anthropic is listed. `harness-runner-wide.json` selects `opencode2`, which has
no harness-specific limits and inherits the runner-wide list.
`harness-unavailable.json` selects an unhosted harness and records `no_route`
with `detail.reason: "harness_unavailable"`. The producer's README at that tag
says how each was captured. The API key examples include a key alone and a
model also available through a subscription. Verify all 15 pairs with
`shasum -a 256 -c SHA256SUMS` in this directory.

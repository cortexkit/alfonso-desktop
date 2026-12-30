# Agent Coordination: launches waiting for a model

These are the Agent Coordination maintainers' pre-tag `agent.details`
recordings for 0.1.15, supplied with their `SHA256SUMS`. The JSON is pinned
byte for byte; the producer has not yet published a tag or commit for this
handoff.

- `waiting-launch.json`: waits for a decision about a pay-per-use key.
- `waiting-launch-concurrency.json`: waits for a free model account slot.
- `waiting-launch-limit.json`: the cause has no `waits_for` value.
- `waiting-launch-started.json`: the launch has moved to `running`.

No recording was supplied for `routing_outage`. The test exercises it by
changing only `waits_for` in a decoded recording.

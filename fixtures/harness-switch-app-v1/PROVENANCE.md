# Prefrontal's app harness-switch samples

- Producer: Prefrontal (Agent Coordination), `test-vectors/harness-switch-app-v1/`
  at tag `harness-switch-app-v1.4` (a lightweight tag pointing directly at
  commit `2a3620846feb54fe67528ccef1f75a2c33e1d4a0`; there is no tag object).
  This tag adds `status-aborted-check-stalled.json`: a switch stopped before
  anything moved, at the check step. The README changes with it.
- SHA-256 of the producer's `SHA256SUMS` file:
  `9e575169f0583d136039863ddda070d2e3cf6b9889e7f5b8a483673c98979b2e`
- Every file, including the producer's `README.md`, is copied byte for byte.
  All files listed in `SHA256SUMS` match it.

The operations are `agent.switch_harness`, `agent.switch_harness_cancel`,
`agent.switch_status` and `agent.switch_status_watch`, plus the fleet row's
`switch` member. Refusals carry a code and a plain message; the app draws its
own words from the code.

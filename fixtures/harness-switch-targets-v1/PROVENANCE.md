# Provenance

Agent Coordination's `agent.switch_targets` samples, copied byte for byte. The
tag `harness-switch-targets-v1` names commit `daf537aab6`.

The SHA-256 of `SHA256SUMS` is
`d85a96724cad12351fa0c7ca31812e0cd645c9ef00991415339f60efb5da2a66`. The
manifest, including the producer's README, was verified before copying.

Each sample's single reply is the bare result payload; the live reply comes
wrapped in `{"result": …}`, and the app's tests read each sample in that
live shape.

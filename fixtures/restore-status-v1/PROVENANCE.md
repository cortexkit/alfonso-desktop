# Restore status on a paired computer

From `cortexkit/callosum`, tag `restore-status-vectors-v1.0` (`cbfa3a809`),
`test-vectors/restore-status-v1`.
Its manifest covers `cases.json`. `crates/core/tests/pin_checksums.rs`
checks the README separately.
The paired status omits the service operation name. A partial restore may
already have tasks, and the list of local recovery actions can be nonempty.

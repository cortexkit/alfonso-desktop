# Project and workspace removal

Copied unchanged from `test-vectors/project-remove-v1/` in `cortexkit/entorhinal`,
tag `project-remove-v1.1`, commit `627bd6f8`.
`crates/core/tests/pin_checksums.rs` checks the manifest, its three JSON files
and the original README. `crates/core/tests/project_removal.rs` replays the
registration previews, requests, receipts and refusals without making a call.
The merge and removal-feed records are not additional Desktop operations.

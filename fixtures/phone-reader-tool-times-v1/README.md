# When a tool call started and ended

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-tool-times-v1/`, at the
annotated tag `occipital-reader-samples-v1` (tag object
`8496f7f8993badd0cc417cac7ee3d15d7adfb8a2`, commit
`0bc1e90c853cb1175c0216d4711c1e6b25f8ffff`); only the case the app's tests
use. Each file here matches the set's `SHA256SUMS`, copied beside it, whose
own sha256 the tag message lists:

    57dd44f1855ac3e940d15e7286bcb070e223c64c71d28dd534beb742da0c1bed  phone-reader-tool-times-v1/SHA256SUMS

A `type: "tool"` part may carry `startedAtMs` (when the call began running),
`finishedAtMs` (when its answer was recorded), both Unix milliseconds, and
`unanswered`, why it ended without an answer. Each is left out when unknown.

`01-opencode-newest-page` is the newest page of a test session on Thalamus's
OpenCode runner, as Occipital serves it: a turn with three calls. `bash`
`ls` ran for 250 ms and `read` failed after 40 ms, so both carry the two
times; a `bash` `date` stored without times carries neither.

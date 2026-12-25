# When a tool call started and ended, in an OpenCode 2 chat

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-tool-times-v2/`, at the
annotated tag `occipital-reader-samples-v2` (tag object
`f4ea86f9d3a7ea95e6dc44f89619b68af6c5ebbf`, commit
`6330c50e3cf229fce48cdbc09d8eaf2f166f163d`); only the case the app's tests
use. Each file here matches the set's `SHA256SUMS`, copied beside it, whose
own sha256 the tag message lists:

    422a9e3cff2be53dd181121065ac2ea16209faa1faff17ffd8bb4fa7fad36c83  phone-reader-tool-times-v2/SHA256SUMS

The same times as `../phone-reader-tool-times-v1`, served from a chat on
Thalamus's OpenCode 2 runner (harness `opencode2`) rather than OpenCode 1.
Occipital now builds every runner's rows the way it builds Broca's, so the
part shape is the one the app already reads; what differs is the chat's own
bytes. Message ordinals count from 1, and a part's `partKey` is the runner's
key for its slot (`"0"`, `"1"`, …), not an OpenCode 1 part id.

`01-opencode2-newest-page` is a turn with three calls. `bash` `ls` ran for
250 ms and `read` failed after 40 ms, so both carry the two times; a `bash`
`date` served without times carries neither.

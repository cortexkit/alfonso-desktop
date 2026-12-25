# Who sent each message the person didn't write

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-notices-v2/`, at the
annotated tag `phone-reader-notices-v2` (tag object
`11b68be3f7d3ef18caad678ec0cced8fde07ca6e`, commit
`1980060abbb64618a93ef21f65779d09fd8c0a9e`). Every JSON file matches the
`SHA256SUMS` beside it, whose own sha256 is
`d10f8ab652dcc1508a8e8a6851f94ebcf1c32584aff24d9fee6194304b2124d8`.

A runner records the module that sent each message it stores. The sending
module can also mark the message: `speaksFor` when the words are another
agent's (a head's brief to its worker, a peer's message), or `notice` when it
is the module's own message to the agent (core's status line). A message from
a module that set neither carries `sentBy`. A message with no mark is the
person's own. Occipital served the set from a test OpenCode 2 session on
Thalamus's runner. The text and the agent ids are invented.

`NN-*.request.json` is what the app sends and `NN-*.json` is what it gets:

| Files | What they show |
| --- | --- |
| `01-page-marks` | The newest page: the person's own message, a head's brief with `speaksFor`, core's status line with `notice`, a module's message with `sentBy`, and the agent's answer. |
| `02-notices-speaks-for` | The notices read for the answer's call: a peer's message rode its result, so the notice carries `speaksFor`. |

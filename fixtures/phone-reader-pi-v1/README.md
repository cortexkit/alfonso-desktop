# A Pi chat as the apps read it

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-pi-v1/`, at the
annotated tag `occipital-reader-samples-v3` (tag object
`4de953dbc858916493ca4c8bc7e65389b39657f1`, commit
`8745905435b4fda5e3034b828997c4b4b4b33833`); only the case the app's tests
use. Each file here matches the set's `SHA256SUMS`, copied beside it, whose
own sha256 the tag message lists:

    ef1455ad092e9aadd95dda6ef614cc7511abccd1a8dc769ac0f887976dda63a1  phone-reader-pi-v1/SHA256SUMS

Pi chats run on Thalamus's Pi runner (runner `thalamus-pi`, harness `pi`), and
every request names `harness: "pi"`. Their rows have the shape of a Broca
chat's: a tool call is one `type: "tool"` part with its result folded in, and
the result's own message, which Pi stores separately, stays as a `tool` row
with no parts. Pi's empty setup entry is left out.

`01-pi-newest-page` is the newest page of a real Pi session that Thalamus
recorded: three of the person's messages and the replies to them, the first
reply making a `bash` call whose result is 10 bytes. It is the chat's first
page, so it offers no older one.

# A Pi agent's steps with tool calls, each under one key

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-live-ids-v3/`, at the
tag `phone-reader-live-ids-v3` (commit
`916d1effd04e1176d811b1c46e39fd895ec4f858`). Every file matches the
`SHA256SUMS` beside it, whose own sha256 is:

    3a8e98fd7c0af95332c016a5714f04e4ae84d9c787af94689668b146434dba34  SHA256SUMS

Occipital's own README for the set is kept as `OCCI-README.md`; it says what
each file shows.

Pi is a coding agent that can host an Alfonso. It names a message only when
it stores it, so its runner streams a step's words under a key of its own
(`live-step-1` here). The step's
tool calls run after the step is stored, and the runner's events about them
name the stored id. Occipital sends those calls' frames under the key the
words streamed under, so an app holds one reply for the step: its words and
its calls. A step whose words weren't shown live, such as a call alone, keeps
the stored id on its calls. A call's `callKey` always names the stored id,
on its frames and on its stored tool part, and that is how the app tells a
stored call from one it already shows.

`phone-reader-live-ids-v1` holds the same keys for steps without calls. A v2
of this set exists at Occipital and is not pinned here: its stored tool parts
lacked `callKey` and `finishedAtMs`, which every live page carries.

The test `a_pi_agents_steps_keep_what_they_showed_as_their_calls_run` in
`src/panes/transcript.rs` replays the notices and pages in file order.

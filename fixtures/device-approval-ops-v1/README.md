# Callosum's device approval samples

Copied unchanged from callosum's `test-vectors/device-approval-ops-v1/` at
the tag `device-approval-ops-v1.3` (tag object
`c70d1a9fa3ecb55a73d20ae1854f668bb59b4922`, commit
`bd2ae3d9853c11ebf8d6be4fba350198831a79fe`). It matches the `SHA256SUMS`
beside it in that tree:

    5eb008de20c4a3578d41f4477d854281625121ea25513dc6ffc840ff8ca1d57a  cases.json

Each case is a request to callosum's real handlers, from a caller the daemon
stamped direct or from one it did not, and either the `reply` callosum sends,
bare, or the `error` code and message it refuses with; on the wire a refusal
is an error frame with that code and message. The cases read a join and a
removal, answer each with approve and cancel, cancel a join without a code,
refuse a join's approval without one, refuse a code that does not match for
each kind before anything is signed or sent, refuse a caller that is not
direct, and record a declined operator prompt. A join card carries no code
and no fingerprint; a removal card carries both. Cloud times are decimal
strings. The cards and keys are synthetic, and both cards' code, which the
answers type, is `877037854794`.

The cases whose ids start with `pair_` add a computer that joins with one
sign-in: a `join` card with `"computer_pair": true`, which no other card
carries. Its 12-digit code, typed from the joining computer's screen, is
`672945872477`; a join's code from the other cases is refused for it.

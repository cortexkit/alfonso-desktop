# phone-reader-account-wait-v2

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-account-wait-v2/` at the
annotated tag `phone-reader-account-wait-v2` (tag object
`5cc20f8610a6ebd85e6c501172b380dad339b060`, commit
`2965a404a39a987150ca6752a2acd430a8438fb7`). Every file matches the folder's
`SHA256SUMS`, whose own sha256 is
`5757ee61ba49cc79a4be9517d20463f3d15eee0e1c000f832428064114bde7b8`. Occipital's
own README, which is the spec, is `OCCI-README.md`.

What the apps get when no model account can serve an agent right now (runner
contract llm-runner 0.8.41): a send refused at once (files 01 to 04 and 08;
01 to 03 are byte for byte `phone-reader-account-wait-v1`), a send held for
the next turn and refused when that turn came (05 to 07), and a turn that
ended on the account (09 to 12).

`crates/wire/src/wire/outbox.rs` and `crates/wire/src/wire/transcript.rs`
decode them.

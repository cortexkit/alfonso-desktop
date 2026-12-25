# Source

Repository: CortexKit/claustrum (Credential Vault), tag `secret-key-unusable-v1`
(commit `b75087bbef89efecc6380264ea5169db1435089c`), taken before the tag
and unchanged in it.

- Hand-over folder: `secret-key-unusable-v1`, on 24 December 2026.
- Branch: `refusals-1223`, at commit `6c50cb643ee8a2defec2bfebe9cb14b34605fc51`
  (`6c50cb64`). All ten files here match
  `crates/credentials-module/tests/vectors/secret-key-unusable-v1/` at that
  commit byte for byte.
- sha256 of `SHA256SUMS`: `1eb745891e5ea308433a6833a58c71ef209a4e9de14786b2f51c160a152f42aa`

`README.md` and `SHA256SUMS` and the eight `.json` captures are kept unchanged
under their hand-over names. `SHA256SUMS` covers the eight JSON files, which
match `shasum -a 256 -c SHA256SUMS`; `README.md` is outside it and is pinned by
its own digest in `crates/core/tests/pin_checksums.rs`, along with `SHA256SUMS`.

What they show: `operator.op` carrying `admin.secret_put` on the trusted
desktop route and `secret.deposit` on the paired phone route, each refusing a
15-byte key (`reason` `too_short`, `min_length` 16), placeholder text
(`placeholder_text`), and an unsendable character (`unsendable_character`),
then storing a 16-byte key (`stored`). Nothing is stored by a refusal, no name
is taken, and after the three refusals a corrected key with the same name (and
for the phone the same deposit id) is stored. The replies carry no key or
length.

Read by `crates/wire` and `crates/core/src/below/secrets.rs` tests and by the
Secrets window tests in `src/panes/sign_ins/secrets/tests.rs`, which replay the
`operator.*` captures through `decode_put` and the page's refusal words.

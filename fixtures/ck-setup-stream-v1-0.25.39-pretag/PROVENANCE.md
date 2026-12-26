# Provenance

- Repository: `subconscious`
- Producer path: `vectors/ck-setup-stream-v1`, copied on 25 December 2026 from
  the `shared-ckdesk-readers/ck-setup-stream-v1-0.25.39-pretag` handoff before
  the set had a tag.
- Commit: `09727fb6c509a02bc00e34f97423593150b0ad95` ("an account that is no
  administrator gets the command for one"), before the set had a tag. Replace
  it with the tagged set, in a directory of that name.
- For: `ck setup operator-prompt --stream` on its own from core 0.25.39 on: the
  part `done`, `limited` (password refused), `limited` with `reason`
  `needs_administrator` and an administrator's shell command, `not_now`, and a
  computer where nothing is missing (`keep`).

The handoff held `README.md` and the five `.jsonl` files, with no `SHA256SUMS`
of its own. All six are the producer's, byte for byte and never edited: each
one was compared byte for byte with `vectors/ck-setup-stream-v1/` at that
commit and matches the corresponding line of that commit's producer
`SHA256SUMS` (including `README.md`). Their six SHA-256 digests are pinned in
`crates/core/tests/pin_checksums.rs` (`archived`), so only this subset is
checked rather than a manifest listing files not copied here. `PROVENANCE.md`
is the only file here not from the producer.

# Provenance

- Repository: `subconscious`
- Producer path: `vectors/ck-setup-stream-v1`
- Commit: `a1e285c7ca5f707e69f2dfd895969ba61d739f1f`,
  copied before the set had a tag. Replace it with the tagged set, in a
  directory of that name.
- For: what setup says from CortexKit service 0.25.37 on. An installed part that
  is too old is updated first (`update-first*`), the administrator's question
  can have headings (`operator-prompt-*`), and the end can say whether settings
  protection is on (`protection-*`).

`fixtures/ck-setup-stream-v1/` stays beside it: that is what an older service sends.

Every file but this one is the producer's, byte for byte, checked against its
`SHA256SUMS`, which covers `README.md` too.

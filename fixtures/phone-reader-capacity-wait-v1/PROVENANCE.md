# Capacity-wait samples

- Repository: `occipital`
- Producer path: `crates/occipital-app-reader/test-vectors/phone-reader-capacity-wait-v1`
- Tag: `phone-reader-capacity-wait-v1` (tag object
  `7d4e4c33d5bff179cc46bc9c25902d8f3811b92d`)
- Commit: `dc55a91a6b28c08def47fffe5cb4c334c1fc8dc7`
- SHA-256 of the producer's `SHA256SUMS` file:
  `0f87cd0daf3a0f667824decd8459ac87a866a924f044bd9d24f96ac6f7543aef`

The JSON samples and the checksum file are copied byte for byte from the
producer at the tag. `OCCI-README.md` is the producer's README, renamed. The
samples show what the app gets when an agent's model account already runs as
many replies as it may: a paused run, a run that ended, a held message that was
turned away, and a send refused at once.

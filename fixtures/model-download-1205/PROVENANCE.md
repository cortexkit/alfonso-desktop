# Where these files come from

Recorded from the Local AI Engine (`synapse`) that ran on a development Mac on
5 December 2026, at `ck-synapse` commit `49a434b5`. No tag names them. Every
file but this one is the producer's, byte for byte, and `SHA256SUMS` covers
them, the README included. `SHA256SUMS` has the SHA-256
`08d30dc0209f2e8f274c237a38f78bc6cb3475f4eb51addee92d5379d90021cd`, which the
core crate's `pin_checksums` test pins.

The set was recorded with embedding models. The rows of the models for speech
are in `../models-catalog-speech-v1-pretag/`. A download that runs, fails or is
stopped, and a refused removal, are in no recording yet; for those see
`../speech-models-made-up/`. The desktop reads both in
`crates/wire/src/wire/speech_models.rs`.

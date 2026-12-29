# Where these files come from

The Local AI Engine's (`synapse`) own test wrote these replies to
`models.catalog {"task": "transcribe"}`, its contract sample
`models-catalog-speech-v1`. Copied on 26 December 2026, before the engine
tagged it. Every file but this one is the producer's, byte for byte, and
`SHA256SUMS` covers them, the README included. `SHA256SUMS` has the SHA-256
`dd3fd8ab5d2d73571e916df601ad0e40b133c892b3fe2db140d66ecca72b8cc6`, which the
core crate's `pin_checksums` test pins.

Each file holds the request and the whole reply under `response`. The speeds
(`seconds_per_minute`) and times in `both-installed-with-speeds` are fixed test
values, not measurements. A row gives its speed once for each engine that was
checked and once more for the one a job gets when it names none; the desktop
reads the latter.

Replies the set doesn't hold, such as a download that runs or fails, are in
`../speech-models-made-up/`.

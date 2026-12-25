# colliculus-own-spend-limit-v1

Copied byte for byte from Voice and Media's (Colliculus's)
`samples/spend-limit-v1/` at lightweight tag `colliculus-spend-limit-v1`
(commit `95d4ba010c1b3d95552cacb7dbc6b0a0ddb0a582`).
Every sample, `README.md` and `astro/` included, was checked against the
producer's `SHA256SUMS`, whose SHA-256 is
`46c1ed76545bb216f0e070fe5a7b5c6c5a1114eae668b57cd91ec9379bbdcaf2`.

The app reads the voice message's refusal (`voice-message-refused.json`,
`voice-message-card.json`) and computer dictation's ending
(`dictation-ended.json`) from these samples to say that a spending limit
was reached.

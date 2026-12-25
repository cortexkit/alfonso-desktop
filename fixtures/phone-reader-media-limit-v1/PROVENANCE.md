# Provenance

Copied byte for byte from Occipital's `crates/occipital-app-reader/test-vectors/phone-reader-media-limit-v1/` at
tag `phone-reader-media-limit-v1` (tag object `a26553170a71cdfa16c607e8c913b478fcb09d7b`, commit `a26553170a71cdfa16c607e8c913b478fcb09d7b`). Every file was checked against the
producer's `SHA256SUMS`, whose own SHA-256 digest is `ea800354f81cacd74b5a6533bb9dbd411e2a31c4b9f669daf9589f6b8f62fd8d`. The producer's files are unchanged.

What the apps receive when a reply stops on an attachment the model can't take: the run's ending with
`providerCode: "media_limit_exceeded"` (01), the same refusal with only the provider's own code (02), and a
message queued behind it, left unsent with `runnerCode: "media_limit_exceeded"` (03).

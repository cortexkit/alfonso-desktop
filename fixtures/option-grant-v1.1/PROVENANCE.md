# Signed permissions on ordinary cards, with a second key

Approvals' (the module `cingulate`) samples for 0.80.0, copied byte for byte from the producer's
tag `option-grant-v1.1` (commit `b31c671b`) of 25 December 2026. Against the tagged `option-grant-v1` only the
README differs and `tap.json` is new: it records a card's `signing: "tap"` and what becomes of a
signature made with a second key. The
producer's `SHA256SUMS` (SHA-256
`d9f99f20042f5a8a87eb09051120bac402042df5fdb1963f3955c73aa5ae155f`) covers the README and every
JSON recording. The desktop check pins the manifest.

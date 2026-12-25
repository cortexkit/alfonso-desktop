# Basal install-card fixtures, v1.8

Copied unchanged from Basal's `test-vectors/basal-flow-install-cards-v1.8/`
at annotated tag
`basal-flow-install-cards-v1.8` (tag object
`9ccae80e4f8897bd2b2ac41adce075aa81451883`, commit
`876de79bb36176983ceddb068e409670349aaa68`). The seven JSON files match the
producer's `SHA256SUMS` copied here, whose SHA-256 is
`78d32ea683fef39f2e6042d61add93b5f4ce22e12785128dab06776fb620cf51`.
`basals_builtin_grant_fixtures_are_pinned` checks the manifest and all its entries.

The five `consent.request` captures are Basal's outgoing requests, not desktop
replies. Tests place their `capabilities` or `comparison` fields on cards from
existing Cingulate desktop replies without changing the saved captures. The two
catalog previews stay with the tagged set and are checked by checksum only:
they do not record desktop calls.

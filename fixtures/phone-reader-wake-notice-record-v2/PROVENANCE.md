# Where these samples come from

Copied unchanged from Occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-wake-notice-record-v2/` at tag
`phone-reader-wake-notice-record-v2`, which names commit `9ba8a594a27aef2fc3af96c8127ed20ae5b83804` directly.
All 8 sample files match the producer's `SHA256SUMS`, whose SHA-256 is
`9b9446971e22985a9ea14439a268fadd305e8e47b1d417cfbaec94bd658c8737`. `OCCIPITAL-README.md` is the producer's
unchanged `README.md` under a new name; the producer's manifest does not list it.

The set shows one chat with seven wakes for background work that ended. For two of them Occipital serves the
card of the module that ran the work (AFT's), joined to prefrontal's wake row; the others keep prefrontal's own
card. The seventh wake names AFT's notice and carries a second notice beside it, so Occipital serves it with
its wake alone: a card is drawn in the wake's place, and the second notice would go unshown. The templates that draw AFT's
cards are not in this set. They are in the sample set `phone-reader-notice-records-aft-v2`, the folder of that
name beside this one, which the tests read together with this set.

This set replaces `phone-reader-wake-notice-record-v1`, which had the first six wakes.

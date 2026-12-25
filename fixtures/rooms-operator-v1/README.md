# Prefrontal’s operator room replies

These samples are copied byte for byte from `test-vectors/rooms-operator-v1/`
at `rooms-operator-vectors-v1.14` (tag object
`a6dc5cba88e308d098902d0b8c26a64e7f2d3755`, commit
`b7865e146bfaf6a67c5c6e5bc635d5a0c71e949b`). The subset in `lifecycle/`
keeps that tag's producer entries for the samples present here. The full
set in `../shared-rooms-replies-v1/rooms-operator-v1/` is a later tag
(`rooms-operator-v1.17`), so its `SHA256SUMS` files no longer
match the sums below.

    8492ae756ce0ca7b7e13d8e1d89ecddf5030f68a30d81d54c4c37a223ad887ff  SHA256SUMS
    e8236c2b630dfaa414bb6c939820ea2d71f7a26297ae4848d93a7fc19a6c6428  invite/SHA256SUMS
    7e925d0e8be236eb3f27eca289512a3f9e8f9fdc1db7cdf044c85c394caec2e2  lifecycle/SHA256SUMS
    addc5e63a67b18d5e308a6c9a709142ecf2b3f1de8d4955537a6813cc7209569  remove/SHA256SUMS

The running and adjourned channel reads are bare reply values. Each other
sample is an exchange: `request` holds the method and params; `reply` is
what Prefrontal serves inside the success body, or `error` holds its refusal.
Timestamps and ids may be normalized by the producer. See its README in the
full set for capture details.

Successful writes that append room events answer with receipts. The complete
set also includes the typed refusals that the app reads.

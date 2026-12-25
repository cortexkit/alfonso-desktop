# AI Model Routing settings page, recorded, with the paid key question

Samples from AI Model Routing (`cortexkit/striatum`) for `route.settings_page`
and `route.settings_simulate`, recorded from its real handler with invented
data, as `README.md` says. They were copied before the tag
`route-settings-page-v1.1`. `page.json`, `refusals.json` and `simulate.json`
are the ones of `route-settings-page-v1`, which this set replaces.
New is `paid-choice.json`: a computer whose only login is a key with a price
per use, and the question whether tasks may use it by themselves.

Every file is copied byte for byte. `crates/core/tests/pin_checksums.rs` pins
the sha256 of `SHA256SUMS` before it checks each file against that list.

# AI Model Routing settings page, draft 3

Pre-tag samples from AI Model Routing (`cortexkit/striatum`) for its settings
page: `route.settings_page` and `route.settings_simulate`. No tag or commit
names them yet. They are synthetic, written by hand from the contract and not
recorded from the module, as `README.md` says. When the module tags recorded
samples, those are vendored under their tagged name and this folder is
retired.

The files are the module's draft, with one word corrected, as the end of
this note says. `crates/core/tests/pin_checksums.rs` pins the list as it is
now and checks each file against it.

`make.py` is the module's script that wrote the JSON files.

The replies are the bare result. A live reply is wrapped in `{"result": …}`.

Three files differ from the draft that AI Model Routing sent. `make.py`,
`page.reply.json` and `page-change.reply.json` named the reason for an empty
panel seat `no_other_maker`; the finished service answers
`diversity_unmeetable`, so that one word was changed here, and `SHA256SUMS`
lists the changed files. The service's own recorded replies are in
`route-settings-page-v1.1`, unchanged.

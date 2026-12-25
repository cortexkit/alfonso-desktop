# AFT's settings declaration

`config.schema.aft.json` is AFT's reply to `config.schema`, envelope included, copied byte for byte
with its checksum file. It was made by AFT's code at commit
[`6b178e0e1b`](https://github.com/cortexkit/aft/commit/6b178e0e1b1f7094ecb8e1be857328f75ee8306a), on a
Linux test computer in an empty home folder: titles, descriptions, bounds and built-in defaults, with
nobody's saved settings.

`crates/wire/src/wire/settings.rs` checks the bytes, reads the three features AFT offers the setup
wizard from them, and checks that every setting the page lists has a title.

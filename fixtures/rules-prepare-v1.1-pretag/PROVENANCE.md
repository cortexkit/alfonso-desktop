# "Always allow" from a page, signed once for all of a person's computers

Copied byte for byte from Service Connections' (`plexus`) samples on 25 December 2026, before
their tag, under the name `rules-prepare-v1.1-pretag`. They come from its own handlers, with
made-up names, keys and addresses. Each file is one exchange, `{request, reply}`, and a
refusal is the error's `code`, `message` and `detail`.

The app reads the ones about a tool in every step. It has no form for a permission to send
email yet, so it only checks that it can read those.

`SHA256SUMS` covers the README and every recording. `crates/core/tests/pin_checksums.rs` pins
its own digest before it checks each file against that list.

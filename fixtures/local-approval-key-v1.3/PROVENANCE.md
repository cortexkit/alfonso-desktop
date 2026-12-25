# Provenance

Copied byte for byte from `cortexkit/callosum`, `test-vectors/local-approval-key-v1.3/`:

- Annotated tag: `local-approval-key-vectors-v1.3`
- Tag object: `879edd3e6c08e8606a68d04a576262744966ec5c`
- Commit: `7633fe72348f6151be479c1ab94a40daf26a31ba`

`README.md` and `SHA256SUMS` are the producer's, unchanged. The digest of
`SHA256SUMS` itself is
`2ffd6fe02ba7800ab076b850f2e8d79656c8300440278e256168f378ea734f32`.

Used by the tests of this computer's own approval key. `declined` and
`backoff` say why the person's confirmation is missing; `route_closed` has no
reason to give. `status_absent` here doesn't name the computer, so
`local-approval-key-v1.2-preview` stays for the replies that do.

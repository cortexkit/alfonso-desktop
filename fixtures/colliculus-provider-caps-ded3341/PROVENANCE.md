# colliculus-provider-caps-ded3341

Voice and Media's (Colliculus's) settings schema from its build `ded3341`. Both
files are generated from the module's `config.declare`. They and their
`SHA256SUMS` were copied byte for byte after `shasum -a 256 -c SHA256SUMS`
passed:

- `settings-schema.json` (SHA-256 `5ae42264be42ce0bc97a7279ec64d4117b7e3d2bf1d33b2a5e7ed7f811f73ff7`)
  is the whole schema.
- `provider_rate_per_min.json` (SHA-256 `61fd4e658d390a9048125e0b919c3ec1a3aa4c1de390fc74041eb103e3b180f3`)
  is its `/provider_rate_per_min` property on its own, the same JSON value
  as `properties.provider_rate_per_min` in the whole schema.

What changed from the build pinned in
`../settings-census/colliculus.schema.json` (`cde6c1e`): each provider's
request cap now has `minimum: 1`, where it had `minimum: 0`, and its
description no longer says that zero prevents requests: a cap of 0 is gone, and
the smallest cap is one request per minute. The schema also adds a
`gpt_live_call_voice` setting and a GPT-Live choice for `call_model`.

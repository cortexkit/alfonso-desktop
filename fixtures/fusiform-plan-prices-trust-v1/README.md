# Source

What Model Catalog (its repository is `fusiform`) answers to `plan.prices`
before, during and after it withdraws its list of models and prices.

The four files are byte for byte those of the tag `plan-prices-trust-v1`, folder
`test-vectors/plan-prices-trust-v1/`. Run `shasum -a 256 -c SHA256SUMS` from this
directory to check the copies.

`verified.json` and `recovered.json` are one real reply with priced plans. They
differ only in `trust_id`, which names the list the prices came from.
`withdrawn.json` and `unavailable.json` are refusals. The code
`catalog_withdrawn` is the only one that means the list is no longer trusted;
`unavailable` says only that Model Catalog can't answer now.

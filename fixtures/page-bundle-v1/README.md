# Core's page.bundle samples, path form

Copied unchanged from prefrontal's `test-vectors/page-bundle-v1/` at the tag
`page-bundle-ask-v1.1` (commit `564e106845b96759be63e003ab0cb3aa046a415d`);
the folder is the same at `page-bundle-vectors-v1.1`. That folder's
`SHA256SUMS` hashes to
`9586aac8f1ee21cb4cbb497fa2e4029e71894a133e30d6f874aefc25ed462c0c`, and these
files match it:

    5147a291f5095684adde30c38a71c73f3fffc2cc5f9dbc87cc0dc2ae88cbbbcf  bundle-remote-network-no.json
    3bcbd5b935841f32e0cdc0e663185698a4f508f55d8d1cf87bf7f27ae8f7aff5  bundle-remote-network-yes.json
    6120819e5af10e36c77cef643d6658669265fad8a7ca77df7e9d086487e5f7ed  bundle-reused.json
    3cf8aad7e8932b7327dcb3932adb23f92e34f5d2445ed691bacba449becd7e61  bundle-with-omitted.json
    8664dda838dbf4f273a2b88a95a0a4b268dd809fc5bec9019d616754dc767974  manifest-with-omitted.json
    4cd28f81cf8ed07be9cff3354bf6e045e9a3315df60da8a907f4369af124123f  refused-entry-not-html.json
    a409adc1a099f4ca6f77f0016a147141e57028ca90a047cb522c888473ef70c1  refused-session-unknown.json

Only the samples `crates/wire/src/wire/page.rs` reads are copied. Each pairs a
`page.bundle {harness, session, path}` request with core's reply: a sealed
bundle's manifest id, or a refusal. The manifest samples hold the sealed
manifest as core stores it. Ids that differ between runs are markers such as
`<bundle>` and `<artifact:site/index.html:app.js>`; the tests treat them as
ordinary ids. The files the manifest lists are the page AFT, the module that collects a
page's files for core, recorded, in
`../aft-page-collect-v1/site/`.

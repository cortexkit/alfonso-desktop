# Catalog browse v1 samples

`browse.json` records replies from `GET /v1/browse` in the Workers runtime. Each
sample gives the request path, status, selected headers and exact response body.
The synthetic packages include both first-party and third-party names, all three
memory roles, and plugins with and without a connector. To keep the recorded
packages stable, the test inserts each plugin's binding, version and manifest,
browse order and signed status with SQL. The normal D1 projection and browse handler
produce the rows, including the `kind=plugin` page. The cursor walk copies the
cursor from one reply into the next request. Treat cursors as opaque.

`browse-ability.json` records a `kind=ability` page and an unfiltered page that
also includes a skill. It uses separate rows: a first-party ability across all
three platforms and a third-party ability on one platform. The test inserts
their releases with SQL and lets the normal D1 projection produce the browse rows.

`browse-plugin-tools.json` records a `kind=plugin` page with all three shapes: a
plugin with action counts (including zero writes), a plugin with tools listed at
connect time, and a plugin without a connector.

`browse-title.json` records an unfiltered `/v1/browse` page after publishing a
titled package from `@cortexkit`, a titled package from an outside publisher,
and an untitled package. Only entries whose manifests carry a title include it.

From `workers/catalog`, run
`UPDATE_CATALOG_BROWSE_VECTORS=1 bun x vitest run test/browse.test.ts` on Linux to
record the samples and their SHA-256 digests. Without the update flag the tests
check each sample and its `SHA256SUMS` entry against the actual handler replies.

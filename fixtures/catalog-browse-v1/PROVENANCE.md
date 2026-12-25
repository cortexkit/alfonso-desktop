# Source

Replies the CortexKit catalog service recorded in its tests from invented packages.
Its repository is private; its tag is `catalog-browse-title-v1`.

- SHA-256 of `SHA256SUMS`: `179eba4b4663a47d78542617aa8645b13273fd5395b93d18921013e0b40094f9`

Only this note is local. The README and recordings are unmodified copies.
All four recordings match the adjoining `SHA256SUMS`.

The app reads `GET /v1/browse` straight from the catalog, with no credential:
the route is public, and Entorhinal serves no browse read. Summaries are plain
text; one sample's summary holds `**skill**` so a reader that draws Markdown fails.

`browse-ability.json` records two pages from the real route: `?kind=ability` and a mixed
page. An ability row carries counts and platforms. The calendar ability also
declares its namespace.

`browse-plugin-tools.json` records a page with a counted connector, one
that gets its tools when it connects, and a plugin with no connector.

`browse-title.json` records packages with and without a title from two
publishers. Package identity remains the scoped name, never the title.

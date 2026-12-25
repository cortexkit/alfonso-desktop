# Fusiform's catalog replies

`served-payloads.json` is copied from fusiform's
`crates/fusiform-module/fixtures/served-payloads.json` at tag
`catalog-units-v1` (commit `4ee92cb0`).
The evidence texts are shortened here and omit measurement times and
sign-ins; every other value is the producer's.
The SHA-256 of the copy here is:

    fb9ad3a217979f6e9fd7257ab9258da00bd956831f132fbb87fc26f4bd3a34e9  served-payloads.json

Each case is one call on Fusiform's tool provider: the tool call's `request`
(`{name, arguments}`) and the bare `response` the module served. Most are
`catalog.get`, and the tests of this reader use only those;
the others (`catalog.history`, `plan.prices`, `quality.*`) are kept so the
file holds every case Fusiform's does. A model's row sits under `models["<provider>/<model id>"]`, the key
asked for, and holds its facts by name. The app reads:

- `limit.context`: the most tokens the model reads.
- `limit.output`: the most it writes per request.
- `limit.images_per_request`: the most images a request carries.
- `limit.image_bytes`: the most bytes per image.
- `limit.image_long_edge_px`: the longest edge of an image, in pixels.
- `limit.document_bytes`: the most bytes per document.
- `limit.document_bytes_per_request`: the most bytes across all documents in one request.
- `limit.image_long_edge_px.above_images.<n>`: a stricter longest edge once a
  request holds more than n image and document blocks, history included.

The app takes the smallest of the base edge and every conditional one,
because it can't count the images a chat's history already holds. In this
set the Anthropic rows serve 8000 with 3000 above 20 images, and the
first-party attachment case decodes to 3000 that way.

Any fact can be null or absent when the catalog doesn't know it. A row can
also serve an output limit as large as its context, as
`catalog.get — an upstream decision model` does; the app takes that as a
placeholder and not as the model's real limit.

Attachment bounds appear only on first-party rows whose vendors document them;
gateway and alias rows have none. The app keeps its conservative defaults for
absent attachment facts. `limit.document_pages` is also served, but is not a
file count and the app does not use it as one.

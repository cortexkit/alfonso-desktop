# The recorded page

The HTML page and the files it references that AFT (the CortexKit module
that reads an agent's files and collects a page's files for core) collected
when core's
`page.bundle` samples were recorded, copied unchanged from prefrontal's
`test-vectors/aft-page-collect-v1/site/` at the tag `page-bundle-ask-v1.1`
(commit `564e106845b96759be63e003ab0cb3aa046a415d`). Each file's SHA-256
matches that folder's `SHA256SUMS` and the size and SHA-256 that
`../page-bundle-v1/manifest-with-omitted.json` records for it, so a test can
read a whole sealed page and check every file as the app does. Only the seven
files that manifest lists are copied.

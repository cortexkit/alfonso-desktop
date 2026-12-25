# Files on a message, as the apps read them

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-files-v1/`, at the
annotated tag `phone-reader-files-v1` (tag object
`2727be3610e3a043a8d2a836ae0e99bb522abc45`, commit
`d5d6cde71cfbfaf475d854bd07431cc42644f08e`), without the set's own README.
Each file here matches the set's `SHA256SUMS`, copied beside it, whose own
sha256 is:

    9ef61560dcf17b73190a681873e566790d3ef69dd30986de53178f0902f2d673  phone-reader-files-v1/SHA256SUMS

`01-files-newest-page` is the newest page of an OpenCode 2 chat with two of
the person's messages: one of text and an image, recorded from OpenCode
2.2.3, and one of the image alone. Each file is a `type: "file"` part with
its name, type and size in bytes. Occipital can't yet serve the file's own
bytes, so an app shows a file it didn't send by name and size.

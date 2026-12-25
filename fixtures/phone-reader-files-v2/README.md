# Occipital's file samples, second set

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-files-v2/` at the tag
`phone-reader-files-v2` (tag object `f966928b`, commit `f33c2141`). Every
file matches that folder's `SHA256SUMS`, whose own SHA-256 is
`fe7e1f928a41fccf675a813cf7c3dae75872b071cc1faea55d3550c96962455a`, as the
tag message names.

The set replaces the first one for images: a file part on a transcript page
now carries the file's `sha256`, and an image its `width` and `height` as
drawn, after its EXIF orientation. `session.media` reads an image the chat
references by that digest: a thumbnail (`size: "thumb"`, at most 1024 pixels
on its longest side, upright) or the original in pieces (`size: "full"`,
unchanged, so a viewer turns it upright itself). Its refusals are
`unknown_media`, `media_not_image`, `media_too_large_to_thumb` and
`unsupported`.

- `01-files-newest-page`: the page, with two PNGs, a photo drawn 4 by 8 and a
  PDF with a digest and no size.
- `02-thumb`: the photo's thumbnail.
- `03-full`: the PNG's original bytes, in one piece.
- `refusal-media_not_image`, `refusal-unknown_media`: two refusals.

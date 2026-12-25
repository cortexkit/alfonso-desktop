# Avatar image vectors

Copied unchanged from the [avatar repository](https://github.com/cortexkit/avatar)
at commit `28001d6eba8c7250392cbfbf7afea143a01dc52b` (tag
`avatar-identity-colour-v1`), the commit the app's avatar renderer uses.
The seven PNGs are each type's creature in its neutral mood at 256 pixels,
without the shadow on the ground under it. Their colour values are stored as
they are, not multiplied by the pixel's transparency ("straight alpha"). The manifest names the stored type, version and genome
of each; the two hex genome files are kept here by their upstream basenames.
The manifest's tree paths refer to upstream vectors, not files needed for
the image tests.

The library does not ship a checksum file for these vectors. The tag's commit
pins the original bytes; `SHA256SUMS` records the checksums of the files copied
here so the app's tests can detect any change to them.

# Where these samples come from

Copied unchanged from Cingulate's `test-vectors/transient-preview-v1/` at the
annotated tag `transient-preview-v1` (tag object
`ba8faea71f60bfe47fc48f5e4e05946160617145`, commit
`d2c01ac121654a1d2a39dfe633c953ab8d6b7d66`). Every file, the README
included, matches the tag's `SHA256SUMS` beside them, whose own sha256 is
`fb26be03292820dd1f8b4aa1cc54e8c59d1742d9cc8d8e58893f9c132ec9ec69`.

They record what Approvals serves for a consent card that carries a temporary
preview: a text, such as a Mail draft, that Approvals keeps in memory only
and that a device reads with `consent.preview_open` before approving. The
contract is the "Temporary previews (next)" section of Cingulate's
`docs/contracts/consent-phone-v2.md` at the same tag.

The app reads the operator routes (`phone`, `paired_desktop`,
`local_desktop`, `second_phone`); the `requester` steps are the filing
module's side and are only checked to hold no text where the README says
they hold none.

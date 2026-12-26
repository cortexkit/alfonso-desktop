# Provenance

Copied byte for byte from Callosum's `test-vectors/desktop-approver-v2.6/` at tag
`desktop-approver-v2.6` (tag object `ae0f39e36351a8cb66c1c23df82a474e5324a525`,
commit `b48ed07aa3599a910561c306ee49ae2f159cde70`). Both listed files were checked
against the producer's `SHA256SUMS` before copying; that file's SHA-256 digest
is `915618d531b8d46191cbd486b8b441fbabc3d0f223f6f1de29674ea3bbb4e088`.
`README.md` and `SHA256SUMS` are the producer's, unchanged.

Compared with `callosum-desktop-approver-v2.1` (tag `desktop-approver-v2.1`), only
`approval_key_confirm.typed.initial`'s summary ("Let Alfonso …" instead of
"Let Alfonso Desktop …"), `tag`, and `vault_hold.held`'s refusal differ: the held
refusal now carries `detail.reason` `"vault_hold"`. `callosum-desktop-approver-v2.1`
stays for tests of an older computer that sends `fed_not_exposed` with no `detail`.

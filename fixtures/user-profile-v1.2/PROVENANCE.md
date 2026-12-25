# Entorhinal user profile samples

Copied byte for byte from entorhinal's `test-vectors/user-profile-v1/` at tag
`user-profile-v1.2` (commit 06bf7f10fe934cd78798e938f77c4b3dafee642e). `SHA256SUMS` is the producer's; check it with
`shasum -a 256 -c SHA256SUMS` in this folder. `README.md` is the producer's
description of the samples.

The app reads `user.get` for `user.computer_savviness` (1 to 3, absent when
unset), which picks the level a new chat pane starts at.

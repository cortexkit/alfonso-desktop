# BIP-39 English word list

`bip39-english.txt` is the 2,048-word English list of BIP-39, copied byte for
byte from the Bitcoin improvement proposals repository:
<https://github.com/bitcoin/bips/blob/master/bip-0039/english.txt>, fetched
on 10 December 2026 when that repository's `master` was
`c1adae92e056679a24d0849d46a9909e5f3cbf93` (git blob
`942040ed50f7205cafc465496229128ba4f78e75`).

SHA-256: `2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda`
(`shasum -a 256 bip39-english.txt`).

A vault recovery key's 24 words are written in this list. The app uses it
only to mark a typed word that isn't in it while the person types the words
of their other computers' recovery key; the vault's own check decides. Never
edit the file: a test checks it has exactly 2,048 words, sorted and unique.

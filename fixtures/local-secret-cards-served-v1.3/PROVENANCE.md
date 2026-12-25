# Cingulate's served local-secret cards

Copied unchanged from cingulate's `test-vectors/local-secret-cards-served-v1.3/`
at the tag `local-secret-cards-served-v1.3`. Every pinned sample matches its
entry in the producer's `SHA256SUMS`, copied unchanged here. Its SHA-256 is
`3e5abe39da382681f391bc8efa6cdfc47557c3552e2638a7a0de12cd71da2411`.

They replace the `v1.2` set. Since then the cards say "Fonso" where they said
"agent", and the vault's sudo card names the worker it was asked by
(`sudo-vault-worker`: `viaWorker` and `workerTitle`). Since `v1.1`, the ssh cards
carry no purpose from the Fonso: the vault's ssh statements have none, so a
card has no "The Fonso says" line. Since `v1`, `ssh-agent`, `git-push` and `git-fetch`
put their question in `prompt` and a short label in `title`, and sudo takes
its password on its own standard input (`sudo -S -k`), which caps it at 1,022
bytes.

Each case is an approval card that AFT, the module that runs a Fonso's
commands, files to use a secret on this computer:
`sudo-typed` and `ssh-passphrase` ask the person to type a sudo password or an
ssh key passphrase into a sealed field and Send it once; `ssh-agent`,
`git-push` and `git-fetch` ask to use a saved key or credentials once, for an
hour or for the session. For each, `-request.json` is the `consent.request`
AFT filed, `-desktop-list-pending.json` and `-desktop-get-pending.json` are
what Cingulate serves this app for it, and `-watch-created.json` is the watch
item that announces it. Everything in them is invented, the recipient key
included.

The subset keeps the phone's list and get replies for the vault cards
(`sudo-vault`, `sudo-vault-worker` and `ssh-vault`) because the desktop also reads the vault's
local-use statements. It omits the other phone list and get replies and the
vault cards' filings and watch items.

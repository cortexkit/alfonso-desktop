# A small notices file

`sample.md` has the form of the `THIRD-PARTY-NOTICES.md` in every download,
with made-up projects: each kind of line and block the file can hold, once.
Core's tests of Settings' Licenses page read it
(`crates/settings/src/panes/settings/licenses/`), and the app's scenes of that page
show it.

`make.py` writes it with the code of CortexKit's shared
[third-party-notices](https://github.com/cortexkit/commons/tree/master/.github/actions/third-party-notices)
action, so its form is the action's own. The action was at commit
`eab5798f49b5b69b9a16d1ea7dd845980ca7ccf0`, the one the release used then. When the release moves to a commit
that changes the form, run `make.py` with that commit's action. Don't edit
`sample.md` by hand.

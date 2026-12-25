# Core's board vectors

Copied unchanged from prefrontal's `test-vectors/board-versions-v2/` at tag
`board-versions-v2` (commit `a3942baf59dc10a98e23586f2eebffaa1586e227`). They
match the `SHA256SUMS` beside them in that tree:

    50425ff181afdc1b1d23cc5a47177b6a03b7138fd0e1e6b6aa9edb634b8d5c71  state.json
    e653cfda437483836a1bb08a5ae2e1bea36779d6d6fbce497f2928e07731ec89  state-rotten-wait.json
    c987331e092c41d709828d6b2480d41fada5a66ac72ed3248557e8f92786022f  unchanged.json

Each is a `board.state` reply: a board with its lanes, a board with a wait core
judged rotten, and the answer when nothing changed since the version the
request named.

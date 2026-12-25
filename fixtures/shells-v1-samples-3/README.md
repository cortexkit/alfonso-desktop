# AFT `shells/v1` samples

These are the byte-for-byte samples from AFT corpus release and Git tag
`shells-v1-samples-3`, at AFT commit `5df41a8c6a` on main. `SHA256SUMS` is the
producer's manifest; verify it with `shasum -a 256 -c SHA256SUMS` in this directory.

Each sample's `tag`, `method`, `request`, and `reply` describe the exchange;
they are not an envelope on the wire. The management route wraps one-shot
responses as `{"result": …}`. Stream data and errors have their own frames.

`stop.json` holds the one-shot `shells.stop` replies: a confirmed stop, an
already finished task, a pending remote stop, an unconfirmed stop, and a
missing task.

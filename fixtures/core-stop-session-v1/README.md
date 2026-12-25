# Core's answer to a stop of everything

Copied unchanged from prefrontal's `test-vectors/core-stop-session-v1/`, at
the annotated tag `core-stop-session-vectors-v1` (tag object
`5182bf422b49e24b92146bec4b62e51f8db66f01`, commit `ac28d5735ca63d5c99f0f20d12f2523159aba209`). Every
JSON file matches the `SHA256SUMS` beside it, whose own sha256 is
`6432ae5f5becf9824fc86fe323ff0dcfb123d4596538c2d1d23eee3c80495973`.

When the person stops everything an Alfonso (one of the person's agents)
started, its runner asks every
tool provider in the session's plan, core among them, with
`tool.stop_session`. The app never sends this request; it sees core's items
inside the runner's `session.stop_all` reply, under core's provider entry.

- `request.json`: the runner's request, with its `request_id`.
- `reply.json`: core's first reply: a waiting call and sidekick research
  stopped, a worker paused (it can be resumed), and campaigns and a consult
  core couldn't stop, each with a sentence saying why.
- `repeat.json`: the same request after a core restart, answered with the
  first reply byte for byte.

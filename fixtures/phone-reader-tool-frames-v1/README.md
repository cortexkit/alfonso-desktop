# Tool calls on the live display stream

Copied unchanged from occipital's
`crates/occipital-app-reader/test-vectors/phone-reader-tool-frames-v1/`, at the
annotated tag `occipital-reader-samples-v1` (tag object
`8496f7f8993badd0cc417cac7ee3d15d7adfb8a2`, commit
`0bc1e90c853cb1175c0216d4711c1e6b25f8ffff`). Every file matches the
`SHA256SUMS` beside it, whose own sha256 the tag message lists:

    97f9deb9713f3dc52e6e2e801079586a3a1a1ff025b865766c330c6c0657122c  phone-reader-tool-frames-v1/SHA256SUMS

A display read or watch that sends `acceptToolFrames: true` gets a frame
`{"kind": "tool", …}` when a tool call starts (`phase: "running"`) and when
it ends (`answered`, or `unanswered` with the reason). A call frame names
its message, its `callId` (the stored tool part's own), the tool, its
`input`, `startedAtMs`, and on an end `finishedAtMs`, `outputBytes` and
`isError`. `asOfMs` is when the frame was built, so a running call's elapsed
time is `asOfMs - startedAtMs` plus the time since the app received it, by
the app's own clock. A baseline lists the calls still running in `tools`. A
gap loses text, never calls: each call still running is sent again after
it. A run that ends with a call running ends that call `unanswered`
(`interrupted`) before `display_end`.

Occipital built these replies at a fixed time (`asOfMs` 1793500100000) from
a runner's own events. Each `.json` is the read's `{"result": …}`, which has
the shape a watch notice has, and each `.request.json` the request:

- `01-baseline-mid-call`: a baseline while `bash ls -la` runs: the text so
  far in `frame`, the call in `tools`.
- `02-calls-answered-and-a-gap`: from `01`'s `seq`: `ls` answered; a `read`
  runs and answers with an error; a call without identity starts; a gap,
  then that call again.
- `03-run-end-ends-running-call`: the run is cancelled: the call still
  running ends `unanswered` (`interrupted`), then `display_end`.
- `04-same-run-without-tool-frames`: the whole run read without
  `acceptToolFrames`: text, the gap and the end, with no tool frames.

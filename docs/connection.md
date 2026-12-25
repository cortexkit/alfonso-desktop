# The connection to CortexKit

How the app reaches the CortexKit daemon, whether the daemon takes this copy, and how answers reach the window.

## Connecting, and whether this copy is recognised

The app connects with `SubcConsumer::connect_operator_app` on every system. It reads no environment variable: it finds the daemon only through this user's own connection file. `subc-client-rs` runs on tokio and the window on its own thread, so the app keeps a small tokio runtime and a call's answer crosses to the window through a channel. The window shows the link state the connection reports, and the app keeps trying while there is no link.

A signed release app carries the daemon's `operator_app` stamp: on macOS from its code signature, on Windows and Linux only for a process the daemon started itself (hence the launcher). A development build runs as a plain local program, and CortexKit doesn't treat it as Alfonso until it is trusted with `ck app trust`.

One copy runs at a time for each person: a start that finds the lock taken tries for five seconds, because a copy closing for an update holds it a moment longer (`crates/wire/src/instance.rs`), and then asks the window system to bring the open copy's window forward, or has the system say that Alfonso is already open. The launcher does the same when the daemon answers that Alfonso is already running, and neither sends anything to the running copy (`crates/launcher/src/lib.rs`).

Each new connection first asks whether Subconscious recognises this copy, before it reads or sends anything else (`Opened::check` in `src/source/connection.rs`; the rules are in `crates/wire/src/wire/recognition.rs`). A page then stands in place of every window for two kinds of copy only: on macOS an app signed as a development build that isn't trusted or couldn't be checked, which every module refuses, and on Windows and Linux a copy that isn't recognised while the installed one is ready to open. Every other copy opens the workspace, and one line in the log says when it wasn't recognised. Subconscious may answer that it is still looking at the program (`check_incomplete`), as it can right after a start. That is no answer yet: it is asked again every half second for at least 20 seconds while the window stays as it is, and if it never finishes, the workspace opens. The try closes its connection (the one of a development build that can be asked to be trusted stays open until the next try, see `docs/writes.md`) and counts as a failed one, so the next follows after the same growing pause as when Subconscious isn't running (`crates/wire/src/wire/reconnect.rs`), or at once on Check again.

On macOS Subconscious can still refuse a copy whose workspace is open: a released one that is too old or was changed after it was signed, or a development build whose trust was taken back. It then refuses `route.open` for every module with `operator_carrier_required` and one sentence of its own. `crates/wire/src/wire/copy_refused.rs` looks at what the app's requests to modules come to: two modules refused with the same message on one connection, on which no route has opened, are the service's refusal, and a notice stands in place of the panes (`src/module_health/copy_refused.rs`, switched off by `OFFERED` for now). A module that refuses by itself changes nothing. Check again replaces the connection, since the service decides once for each. On every newer connection the app asks for a route to those two modules again and sends nothing over it, because the readers that were refused may wait for minutes. The first route that opens ends the notice.

The try that succeeds makes the app's one connection, which the client brings back by itself after a drop, with no new try. On Windows and Linux the daemon knows only an Alfonso it started, in memory alone, so one that restarted no longer knows the copy that is open. A copy recognised at its first check therefore asks the same two questions again each time the connection comes back (`Again` in `src/source/connection.rs`); no other copy asks, and none on macOS. An answer that fails is asked for four times at most, one that Subconscious is still looking as often as at the start, and a drop ends the question. Only "not recognised, and the installed copy can open" changes anything: from then on the app counts as unlinked, every read and write that borrows the connection finds none (`Slot`), and Alfonso opens itself again or shows the page above (see `docs/writes.md`). Chat messages and room posts wait until the question is answered, so none reaches a module that would refuse it for good.

Each call has a deadline, longer for reads that gather much. A `store_busy` answer from Prefrontal, which promises the request wrote nothing, is sent again within the deadline; from any other module it is final. Some modules wrap a reply's body in `{"result": …}` and others send it bare; tests pin each module's form.

## How data reaches the screen

1. **A source reads or watches.** Fleet-wide feeds start once the daemon connects (`src/source/feeds.rs`). Reads about one Fonso or one place run only for what the window shows, and again when a watch says it changed.
2. **Core decides what the reply means.** List decoders read row by row, so one unreadable row is left out and logged while the rest show. A failed read keeps the last good value. "Absent" and "unknown" are kept apart: a member a module didn't send is not a member it sent empty.
3. **The answer crosses to the window.** At the start of its next frame the window applies what arrived to its state and, when something a reader can see changed, builds the model again. A value is written only when it differs from the one held, so an answer that changes nothing builds nothing.
4. **Only what changed is built again.** The rail, the bars and each pane are kept between frames and built again only when a value they read was written. A long list builds only the rows in or near sight. A test holds each page of a busy sample fleet to a mounted-element budget (`src/screen_tests/mounted_budget.rs`), because the cost of any change follows that count.

Live panes never fall back to sample data. A module that can't be reached reads as a plain sentence ("X isn't running right now"), with the details in the log. Scenes and tests draw the sample fleet; `--sample` shows it in a window.

## Watches

Subscribing succeeds before the module has looked at the request, so a refusal arrives only as how the stream ended (`ended` in `crates/wire/src/wire/mod.rs`). Every watch loop checks it: a refusal is logged and retried after a growing pause, or stops; a clean end waits a moment before reopening, so a watch that ends at once can't spin.

## File transfers

An absolute-path preview reads from this computer only. Its first `operator.file_read` reply gives the size and whole-file digest, or says that a held file is unchanged. For the rest the app asks for up to four raw 1 MiB `operator.file_read_range` pieces at a time and checks the assembled bytes against that first digest. A changed file is read once more from the start. If the operation is unknown, the app keeps the first page and asks for the remaining 32 KiB pages as before, without probing again until the connection changes. Stored artifacts and chat attachments still read from the computer that served them, using their own operations.

An ask upload offers a 1 MiB piece size on `attachment.begin`. If Prefrontal returns a piece size larger than the legacy 47,613-byte default, the app sends the pieces raw; otherwise it sends base64. A retry uses the same upload and chunk size while the service still holds them, skips offsets the service already has, and commits only after every piece has landed, with the service checking the original digest.

## Reads that failed

Everything that arrives, a refusal included, runs the polls again. So a read that is still wanted after a refusal must not simply go again at the next poll: a service that refuses fast would get requests as quickly as the app can send them. `AskAgain` (`crates/wire/src/wire/ask_again.rs`) says when it may: after a pause that grows (`retry_wait`), and at once after an answer, over a new link, or when the person presses Try again. An answer that leaves something out is an answer: it is asked for again only when what was asked about changes.

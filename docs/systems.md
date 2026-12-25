# What differs between systems, and the programs beside the app

Rune, Alfonso Setup, the icon, Linux, and the previews of HTML and PDF documents.

## Rune

The window is drawn with the Rune UI framework, from CortexKit's fork (`github.com/cortexkit/rune`, branch `cortexkit`). Every Rune dependency in `Cargo.toml`, the crates Rune itself patches included, names the same pinned fork commit, because they only compile together; Rune moves by moving that one commit. Where Rune is wrong for the app, the fork is changed and the fault reported upstream, not worked around in the app.

Rune can draw a frame with no window; the `tooling` feature keeps its headless and script flags (`--scene`, `--snap`, `--tree`, `--script` and `--window-script`) in release builds, all look-only. Tests draw this way on all three systems.

## Alfonso Setup

**Alfonso Setup** is a program to set CortexKit up from a window. A rehearsal of the release workflow builds it, a release doesn't, since it isn't offered as a download; `ck setup` installs CortexKit and Alfonso. It is the same build as the app, packed under another name with CortexKit's `ck` program beside it, and all it does is show the welcome, run setup and open the installed Alfonso. `is_setup_program` in `crates/wire/src/instance.rs` tells which one is running, only from how it is packed:

| System | The setup program | Its `ck` |
|---|---|---|
| macOS | bundle identifier `io.cortexkit.alfonso.setup` | `Alfonso Setup.app/Contents/Helpers/ck` |
| Windows | program name `Alfonso Setup.exe` | `ck.exe` beside it |
| Linux | program name `alfonso-setup` | `ck` beside it |

The app decides once at start (`Run` in `src/instance.rs`) and carries the answer. The setup program installs CortexKit with the `ck` packed with it. On a computer that has CortexKit already it starts the installed `ck` instead, at the fixed place setup puts it, to add, repair or open Alfonso (on macOS the system opens the app bundle itself). `command` in `crates/wire/src/setup/inputs.rs` and `Way` in `crates/wire/src/setup/open_app.rs` say which; neither `ck` is ever tried in place of the other. From inside the regular app's own folder it starts nothing (`crates/wire/src/setup/program.rs`). It has one window (`src/dialog/setup/program.rs`), its own lock and log in folders named `Alfonso Setup`, and no saved files. It never connects to the daemon, posts no notifications through the app's service and opens no account or key store.

The release scripts pack it beside the app, with a `ck` that `script/first-install/take-ck.py` took from the signed release index. That `ck` keeps its own signature.

## The picked icon color on macOS

Settings offers a color for the app's icon. `appearance.json` keeps the pick, and `src/dock_icon.rs` applies it as the app starts and at each pick, only in the regular app's own live window:

- **While the app runs** it sets its own icon, through Rune. For Automatic it hands the Dock the bundle's icon back.
- **While the app is closed** the Dock shows what `Alfonso.app/Contents/PlugIns/AlfonsoDockTile.docktileplugin` puts on the tile. macOS loads this plug-in (`crates/dock-tile`) into a process of the system, which it may share with the plug-ins of other apps.

The two agree through `crates/dock-tile/pick`: the app writes the color's id into its own macOS preferences as `AppIcon`, no value for Automatic, and posts a distributed notification named by its bundle identifier. The plug-in takes that identifier from the bundle it lies in, and its class is named by it too, so a development build and the released app stay apart, even in one process. Both read the pictures from the plug-in's bundle.

For Automatic, no value or an unknown id the plug-in puts nothing on the tile. Any view there, even one with the normal icon, would stop macOS from drawing the light, dark, tinted or clear icon. Nothing is ever written into the bundle, and the Finder's own icon for the app isn't changed, because Subconscious checks the bundle's signature at every connection.

`script/test-dock-tile.sh` loads the plug-in out of finished bundles and checks what it puts on a tile.

## File pickers and the desktop's look on Linux

On Linux the app switches its dumps off first thing (`PR_SET_DUMPABLE`), so that no other program of the person can read its memory. From then on its files under `/proc` belong to root. The desktop's portal, which shows file pickers and tells the light or dark look and the text size, opens one of those files to see who is asking, can't, and refuses the app.

So the portal's connections to the desktop's bus are made by a small program with nothing to protect, `alfonso-desktop-bus` (`crates/bus-helper`), which sits beside the app. It connects, passes the connected socket to the app and closes its own copy; the bus goes on naming it as the caller. The app starts it when the first connection is wanted and it ends with the app. Rune takes the connections through `rune::set_portal_bus`. Anything else the app ever asks of the portal has to go this way too. Notifications and the key store are other services, which don't look at `/proc`, so they are reached directly.

## What a Linux system must have

The downloads leave out the libraries that have to fit the system they run on: those of the window system, which winit loads by name while the app runs, and the Vulkan driver. Before a live window opens, `check` in `src/linux_startup.rs` tries each of them, for Wayland or X11 as winit will choose, and looks for a Vulkan driver by Rune's own search. What is looked for, the packages it comes in and the words are in `crates/core/src/start_check.rs`; the list there has to follow winit when Rune's pinned commit changes.

When something is missing, no window opens. The app writes one line to standard error for the program that started it, such as `ck app open`, tells the person in a system notice and in the log, and ends with exit code 78:

`{"event":"cannot_start","code":"library_missing","message":"Alfonso needs one more package on this computer.","command":"sudo apt install libxkbcommon-x11-0"}`

`command` is left out on a system whose packages aren't known; the message then names the files. A driver that is installed and doesn't work has the code `driver_unusable`, no command and exit code 1.

`alfonso-desktop --check-start` runs the check alone: no window, no notice and no log, only that line, or `{"event":"can_start"}` and exit code 0. Where the session has no display, as over SSH, only the driver can be checked, and the line says `"display":false` too.

A window that can't open for another reason ends the app with a line in the log and a system notice (`exit_for_window_error`), because nobody reads the error output of a program the desktop started.

## Agent HTML pages

Prefrontal seals a page with every file it references (`page.bundle`). The app reads the whole bundle and checks each file's size and SHA-256 before showing it, so the page never has a route back to the daemon. `crates/page-view` shows it in a fresh, non-persistent system web view per OS (WKWebView with Lockdown Mode, WebKitGTK, WebView2), attached as a native child of the app's window, that gets files only through the app's own scheme. WebRTC, device permissions and loads from this computer and its local network are refused, which the crate's `measure` feature checks in the real view. A page shows only where that check has run and passed: macOS, and Linux under X11. On Windows it is off until measured (`--pages` turns it on), and under Wayland the reader shows the page's source. The app hides the view while a dialog or menu would be under it.

## PDF previews

The app shows PDF pages as images. Only the renderer links the PDF library (Hayro). Running it in a separate process isolates parser failures; it isn't an operating system sandbox. `crates/pdf-renderer/tests/confined.rs` checks that the app has no dependency on the parser.

- **`alfonso-pdf-wire`** (`crates/pdf-wire`): the one request and one reply, in a versioned fixed binary layout: measure a document (its page count and each page's upright size) or render one page at a pixel width as opaque RGBA. It holds the limits (32 MiB of document, 1 to 5,000 pages, images up to 4,096 × 6,144 and 12 million pixels) and checks each field before allocating. Its `test-support` feature generates the test documents in code, so no PDF file is kept in the repository.
- **`alfonso-pdf-renderer`** (`crates/pdf-renderer`, the program `alfonso-desktop-pdf`): reads one request from standard input, writes one reply to standard output and exits. It receives document bytes, not a file name. It limits live Rust allocations to 256 MiB, not the total process size.
- **`alfonso-pdf-client`** (`crates/pdf-client`): the app keeps one `Service` (`src/state/pdf.rs`), made the first time a preview needs it. It runs at most two renderers at once across the app, gives each run five seconds from start to exit, checks every reply against its request and the exit status, and kills and reaps a run that is late or no longer wanted. Each preview takes a `Viewer` whose newest demand replaces the last; page counts and pages in sight go before the one page read ahead, and a viewer holds at most 24 million pixels of replies on their way or waiting to be taken. The renderer starts with an empty environment (only `SystemRoot` on Windows, with no console window), in its own folder, with its error output discarded.
- **The preview** (`src/panes/pdf.rs`, its rules in `crates/core/src/panes/pdf/`): one component for every reader that shows a PDF. Requests start from the poll, never from a draw. An answer wakes the app through Rune's waker, with no timer, and only the window showing that preview takes it; panes elsewhere are not built again.

Only the app's own place says where the files that come with it are (`crates/own-files`), after following links to the real program; never a setting, the current folder or a search of `PATH`:

| Build | The renderer |
|---|---|
| macOS app bundle | `Alfonso.app/Contents/Helpers/alfonso-desktop-pdf`, signed before the app with the app's identifier followed by `.pdf-renderer` |
| Windows release | `alfonso-desktop-pdf.exe` beside `Alfonso.exe` |
| Linux release | `alfonso-desktop-pdf` beside `alfonso-desktop`. Subconscious starts the app from a copy in memory, which has no folder; then it is the folder setup installs the app in, `cortexkit/apps/alfonso-desktop` in the person's data folder |
| A build that isn't bundled, on any system | beside the program, where `cargo build` puts it |

Settings' Licenses page finds `THIRD-PARTY-NOTICES.md` by the same rule: in `Alfonso.app/Contents/Resources`, or beside the program. It is read once, away from the window's thread, the first time a window shows the page (`src/panes/settings/licenses_page.rs`), and a file core's parser can't follow to its last line shows as unreadable, never as a shorter list.

If the renderer is missing or won't start, the app still starts. The reader reports that previews are unavailable and keeps Open in… wherever it was already available. If measurement fails, the reader reports a file error. If just one page fails, it shows the error in that page's space and keeps the others.

The renderer's tests run the real program over the pipe. The client's tests run a stand-in renderer (`alfonso-pdf-fake-renderer`) that can delay or corrupt a reply or stop answering. The gate also builds both programs explicitly and runs the window tests in `panes::pdf::tests::real_renderer` on Linux, Windows and macOS (on macOS only when a graphics device is present). `README.md` gives the commands.

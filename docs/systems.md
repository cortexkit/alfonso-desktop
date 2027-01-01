# What differs between systems, and the programs beside the app

Rune, Alfonso Setup, the icon, Linux, and the previews of HTML and PDF documents.

## Rune

The window is drawn with the Rune UI framework, from CortexKit's fork (`github.com/cortexkit/rune`, branch `cortexkit`). Every Rune dependency in `Cargo.toml`, the crates Rune itself patches included, names the same pinned fork commit, because they only compile together; Rune moves by moving that one commit. Where Rune is wrong for the app, the fork is changed and the fault reported upstream, not worked around in the app.

Rune can draw a frame with no window; the `tooling` feature keeps its headless and script flags (`--scene`, `--snap`, `--tree`, `--script` and `--window-script`) in release builds, all look-only. Tests draw this way on all three systems.

## Files on a disk that refuses them

Files that go through `Saves` (`src/snapshot_writer.rs`) are written away from the window's thread. What the disk refuses is tried again after 2 seconds, then after a pause that grows to 30, at once when something newer is to be saved, and once more as the app closes. After 5 seconds without the drafts on the disk the status bar says so. The question before the app closes makes one more try (`drafts::lost_by_closing`) and names the words when that fails, too.

## Closing and quitting

Closing a window asks first when that would lose something (`src/dialog/before_closing.rs`). Quit asks only on macOS, where Rune gives the app a quit request with its reason. A logout, a restart or a shutdown (`SessionEnd`), and a request whose reason isn't known, are let through, because an app that holds them up calls the whole logout off. Windows and Linux end an app by closing its windows, which ask one by one.

## Alfonso Setup

When Setup reports that it can add this computer by a code, the window runs the installed `ck account login --pair --json --new` while installation continues. A newer code replaces the old one; the code goes away when it is used, expires, or the window ends the run. Live codes stay out of Setup’s stream, saved files, and windows a script drives. If Setup sends no offer or says to sign in the older way, the original progress and ending stay as they are.

The account and approving device are shown beside **Continue** before this computer connects to its peers. That press runs the account acceptance; the hub step waits for Setup’s `end`. If the hub step asks what to do with local work, the window can open the same review as Computers, for a computer named in that reply. Skipping that review leaves the computer added. The existing sign-in alternative on the code page opens only the account program’s one-use loopback address, and waits for the code process to exit before starting sign-in.

**Alfonso Setup** installs CortexKit and Alfonso together. Each release builds a first-install download and a separate app update for each system. Setup uses a copy of the app executable. On macOS, `script/release/mac-setup-program.py` gives the copy a different build UUID before signing, so local network prompts name the app that asked. It also sets a marker that makes the copy exit if it runs outside the Setup bundle. On Windows and Linux only the executable's name changes. `is_setup_program` in `crates/wire/src/instance.rs` tells which one is running from how it is packed:

| System | The setup program | Its `ck` |
|---|---|---|
| macOS | bundle identifier `io.cortexkit.alfonso.setup` | `Alfonso Setup.app/Contents/Helpers/ck` |
| Windows | program name `Alfonso Setup.exe` | `ck.exe` beside it |
| Linux | program name `alfonso-setup` | `ck` beside it |

The app decides once at start (`Run` in `src/instance.rs`) and carries the answer. The setup program installs CortexKit with the `ck` packed with it. On a computer that has CortexKit already it starts the installed `ck` instead, at the fixed place setup puts it, to add, repair or open Alfonso (on macOS the system opens the app bundle itself). `command` in `crates/wire/src/setup/inputs.rs` and `Way` in `crates/wire/src/setup/open_app.rs` say which; neither `ck` is ever tried in place of the other. From inside the regular app's own folder it starts nothing (`crates/wire/src/setup/program.rs`). It has one window (`src/dialog/setup/program.rs`), its own lock and log in folders named `Alfonso Setup`, and no saved files. It never connects to the daemon, posts no notifications through the app's service and opens no account or key store.

The release scripts pack it beside the app, with a `ck` that `script/first-install/take-ck.py` took from the signed release index. That `ck` keeps its own signature.

On a clean GitHub-hosted Mac, `script/release/first-install-macos.sh` checks the finished Setup archive, runs its bundled `ck` as Setup does, then checks the service and opens the installed Alfonso; that Alfonso comes from the public release list, not necessarily the archive's release. It takes Setup's offered postponements without entering credentials and does not test Touch ID or the dialog macOS may show when someone opens a downloaded file.

## Window appearance

Alfonso Setup uses the system’s light or dark appearance. On first launch the regular app takes that preference from Rune before painting and saves it in `appearance.json`. A previous installation with saved windows or views but no appearance file keeps Light. After that, **Settings → Appearance & input** sets Light, Warm or Dark for all windows, independently of the system. PDFs and HTML pages keep their original colors.

## The picked icon color

`appearance.json` keeps the Settings pick. Only the regular app's own live window applies it through Rune, before opening the first window and at each pick.

- **macOS:** `src/dock_icon.rs` shares the pictures and the pick with the Dock plug-in (`crates/dock-tile`). The app writes `AppIcon` in its preferences and notifies the plug-in by bundle identifier, so released and development bundles stay apart. Automatic leaves the tile to macOS, including its light, dark, tinted and clear styles. Nothing is written into the signed bundle or changes its Finder icon. `script/test-dock-tile.sh` checks the plug-in out of finished bundles.
- **Windows and Linux:** `src/desktop_icon.rs` embeds each system's own artwork. It replaces only the icon file that setup's Start menu shortcut or desktop entry already names: `%LOCALAPPDATA%\Alfonso\app-icon.ico` or `$XDG_DATA_HOME/Alfonso/app-icon.png` (default `~/.local/share/Alfonso/app-icon.png`). On Linux it also replaces `icons/hicolor/256x256/apps/io.cortexkit.alfonso-desktop.png` in the same data folder, where setup has put that picture: a desktop entry that names an icon instead of a file shows a new pick in GNOME's dock when Alfonso is opened the next time, while a fixed file keeps its first picture until the person signs in again. It leaves an unchanged file alone, never makes the folder, and notifies Explorer after a replacement. Automatic restores the normal icon. Without a Wayland window icon protocol the desktop can use the icon from the desktop entry instead.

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

On Wayland, Alfonso remembers each window's size and whether it was maximized, and the compositor chooses where it opens.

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

The document reader opens your local copy of a stored file without replacing your changes; Open the original again opens an unchanged copy beside yours.

The renderer's tests run the real program over the pipe. The client's tests run a stand-in renderer (`alfonso-pdf-fake-renderer`) that can delay or corrupt a reply or stop answering. The gate also builds both programs explicitly and runs the window tests in `panes::pdf::tests::real_renderer` on Linux, Windows and macOS (on macOS only when a graphics device is present). `README.md` gives the commands.

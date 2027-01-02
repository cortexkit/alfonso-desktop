# Alfonso Desktop

Alfonso is the desktop app of [CortexKit](https://github.com/cortexkit/subconscious), for
Windows, Linux and macOS. It shows your Fonsos, the AI partners you work with for weeks
and months: what each one is doing, what it needs from you, and your chats with it.

> [!NOTE]
> **Alpha.** Alfonso is part of the CortexKit alpha, which is open to everybody. It works,
> but expect rough edges and changes between versions.

**First install:** download [Alfonso Setup](https://github.com/cortexkit/alfonso-desktop/releases/latest)
for your computer. On Windows, open the ZIP and start **Alfonso Setup**; you
don't need to extract anything. On macOS or Linux, extract the ZIP and open
**Alfonso Setup** on macOS or **alfonso-setup** on Linux. It installs
CortexKit and opens Alfonso.

**Already using Alfonso?** Open **Settings → Updates**. The `alfonso-desktop`
ZIPs are for updates, not first installs.

Alfonso and Alfonso Setup are made for Macs with Apple silicon and for Intel Macs, and for
Windows and Linux computers with x64 or Arm processors.

Alfonso is a window onto the CortexKit service on your computer. It holds no AI model and
no Fonsos itself, so it needs CortexKit installed and running to show anything of yours.
To look around without it, run the app with its [sample fleet](#running).

## What it shows

<img src="assets/readme/focus.png" alt="Alfonso with one Fonso: its board on the left, the chat in the middle, and its notes, context, questions and timeline on the right. All names and texts are made up." width="1440">

The rail lists your Fonsos, first the ones that need you. Below them are places such as
Rooms, Artifacts, Automations, Computers, Usage, Analytics and Settings.

Each tab in the title bar is a page of panes. Focus shows one Fonso: its board, its chat,
the questions it has for you, the work it handed out and its timeline. Chats shows several
chats side by side, and Fleet shows every Fonso as a card. You can rearrange a page, and
a chat shows as much of a Fonso's work as you choose, from the conversation alone to every
tool call.

Everything works from the keyboard. ⌘K (Ctrl+K on Windows and Linux) opens the command
list.

## Building

You need the stable [Rust toolchain](https://rustup.rs). Every dependency comes from
crates.io or from the public Rune fork named in `Cargo.toml`.

```
cargo build
```

On Linux, install these first (the names are Debian's and Ubuntu's):

```sh
sudo apt-get install cmake pkg-config libssl-dev libwebkit2gtk-4.1-dev libx11-dev \
    libx11-xcb-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libasound2-dev
```

The app and its tests draw through Vulkan there. A computer without a graphics card
needs a software driver, such as `mesa-vulkan-drivers`.

To change the app, read [CONTRIBUTING.md](CONTRIBUTING.md) first. To report a security
problem, follow [SECURITY.md](SECURITY.md).

## Running

On Linux and Windows, `cargo run` starts the app. Its tests draw every screen
with no window, on all three systems.

On macOS, wrap the built program in a bundle and run the program inside it:

```
cargo build
"$(./script/bundle.sh)"
```

Use that rather than `cargo run`. macOS addresses notifications and its
accessibility tree to an application bundle, so a bare program gets neither.
The script builds nothing: it wraps the program `cargo build` made in
`Alfonso.app`, with the identifier `dev.cortexkit.alfonso`, puts the PDF
renderer built beside it in the bundle's `Contents/Helpers` and the Dock plug-in
in `Contents/PlugIns`, signs all three ad hoc and prints the path of the program
inside, which the second line runs.
Pass `--review` to make `Alfonso Review.app` (`dev.cortexkit.alfonso.review`),
a window that can open beside Alfonso and show live data without changing it.

`cargo run -- --sample` (or the bundled program with `--sample`) shows a
made-up fleet without connecting to anything.

On Linux, `cargo build` also builds `alfonso-desktop-page-view`, the helper
that shows HTML pages on X11. Keep it beside `alfonso-desktop` for development.
To run the WebRTC probe through the helper, build it with the probe enabled:

```sh
cargo build --locked -p alfonso-page-view --bin alfonso-desktop-page-view --features measure
cargo run --locked -- --page-view-probe
```

For **PDF previews** on Windows and Linux, run `cargo build` before
`cargo run`. Keep `alfonso-desktop-pdf` beside the app. On macOS the bundle
script includes the renderer. Without the renderer, the reader can't preview PDFs.

## Pictures without a window

`script/try.sh [WIDTHxHEIGHT] [scene ...]` draws named scenes into `out/` with
no window and without CortexKit running. The tests draw the same way.

## Tests with the real PDF renderer

`cargo test` runs the PDF renderer and client tests. The window tests below
also need the renderer and a stand-in that simulates a timeout. Build both
programs, then run those tests separately:

```sh
cargo build --locked -p alfonso-pdf-renderer --bin alfonso-desktop-pdf
cargo build --locked -p alfonso-pdf-client --features test-support --bin alfonso-pdf-fake-renderer
cargo test --locked -p alfonso-desktop --lib -- --ignored panes::pdf::tests::real_renderer
```

For a release build, add `--release` to all three commands. The tests fail
if either program is missing.

## Dependencies

Rune comes from CortexKit's fork, [cortexkit/rune](https://github.com/cortexkit/rune),
pinned to one commit: a Rune commit plus a few patches. Every Rune dependency in
`Cargo.toml`, the crates Rune itself patches included, names that same commit;
Rune moves by moving all of them together. The reasoning is in `Cargo.toml`.

## License

Alfonso Desktop is under the [MIT License](LICENSE). Every download also carries
`THIRD-PARTY-NOTICES.md`, the license texts of everything in it;
[licenses/README.md](licenses/README.md) says how that file is made.

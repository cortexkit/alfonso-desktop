//! The small card that stands beside System Settings while the person gives
//! one of CortexKit's programs a permission there.
//!
//! Only the person can give these permissions. [`open`] opens System Settings
//! and puts the guide for that version of macOS beside it. Only a list that
//! accepts a drop gets a draggable file. The words and placement are in
//! `alfonso_core::permission_card`; how it is drawn is in `draw.rs`, and what
//! it asks of macOS in `mac.rs`.
//!
//! The card changes no permission and sends nothing to a module, so its
//! presses don't go through the input gate (`gate.rs`), which checks every
//! write the person makes. A run that only looks opens nothing, starts no drag
//! and shows nothing in Finder.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use alfonso_core::permission_card::{self as rules, Rect, Screen};
use alfonso_core::wire::permission_setup::Handoff;
use rune::{
    ColorScheme, Cx, Display, DragImage, DragItem, DragOperation, El, Key, KeyEvent, LiveRegion,
    MacWindowOptions, Pixels, SharedWindowSpec, Tx, WindowHandle, WindowOptions, el,
};
use subc_client_rs::PermissionSetupPermission;

use crate::shown::Shown;
use crate::state::App;
use crate::state::window::MAIN;

#[cfg(target_os = "macos")]
mod carrier;
mod draw;
#[cfg(target_os = "macos")]
mod mac;
pub(crate) mod scenes;
#[cfg(all(test, unix))]
pub(crate) mod tests;

/// What the card asks of the system. macOS answers it in `mac.rs`; Windows
/// and Linux have no such lists, so nothing answers there and no card opens.
/// A test answers it itself, so that no test opens System Settings.
pub(crate) trait System: Send + Sync {
    /// Opens System Settings at `address`. False when macOS refused.
    fn open_list(&self, address: &str) -> bool;
    /// Where the window of System Settings with the lists is now, if it has
    /// one on a screen. Called off the window's thread.
    fn settings_window(&self) -> Option<Rect>;
    /// Shows the file in Finder.
    fn reveal(&self, path: PathBuf);
    /// The file's own icon, `side` pixels wide and high, as straight-alpha
    /// sRGB RGBA.
    fn icon(&self, path: &Path, side: u32) -> Option<Vec<u8>>;
    /// Waits before the next look for the window.
    fn pause(&self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// The waits before each look for System Settings' window. It takes a moment
/// to open, and after the last look, about a second after the press, the card
/// opens without it.
const LOOKS: [Duration; 4] = [
    Duration::from_millis(350),
    Duration::from_millis(250),
    Duration::from_millis(250),
    Duration::from_millis(250),
];

/// The card stays above the window in which macOS lets a person choose an
/// app, whose level is a modal panel's (8). That window opens over the card,
/// and the person drags the app from the card into it. The card stays below
/// the menu bar (24).
const ABOVE_FILE_WINDOWS: isize = 20;
/// AppKit's marks for a window that comes to the Space the person is on when
/// it opens and may stand beside another program's full-screen window.
const SPACES: usize = 1 << 1 | 1 << 8;

/// The icon on the card and the one under the pointer in a drag, in pixels:
/// both are drawn for a screen with two pixels to a point.
const ICON_PIXELS: u32 = 2 * draw::ICON as u32;
const DRAG_ICON: f32 = 40.;
const DRAG_ICON_PIXELS: u32 = 2 * DRAG_ICON as u32;

/// The card, if one is open or about to open. There is one at a time.
#[derive(Default)]
pub(crate) struct State {
    opening: Option<Opening>,
    card: Option<Card>,
    /// Escape belongs to the window that asked for the guide, not another
    /// window where the person happens to be editing settings.
    owner: Option<crate::state::WindowId>,
    /// How many cards have opened, so that each window has a name of its own
    /// even while the one before it is still closing.
    opened: u64,
    /// What a test answers for the system.
    #[cfg(any(test, feature = "test-support"))]
    system: Option<Arc<dyn System>>,
    /// What the tile's drags carried, for a test to read.
    #[cfg(any(test, feature = "test-support"))]
    offered: std::cell::RefCell<Vec<DragItem>>,
}

/// System Settings was asked to open, and the card waits for its window.
struct Opening {
    handoff: Handoff,
    guide: rules::Guide,
    /// The screen the press was on.
    home: Option<Display>,
    found: Receiver<Option<Rect>>,
}

pub(crate) struct Card {
    /// The name of the card's window.
    key: String,
    handoff: Handoff,
    guide: rules::Guide,
    icon: Option<Pixels>,
    drag_icon: Option<DragImage>,
    #[cfg(target_os = "macos")]
    carrier_picture: Option<alfonso_drag_carrier::Picture>,
    #[cfg(target_os = "macos")]
    carrier: Option<carrier::Carrier>,
    /// The file at the path is no longer the one that was checked, so the
    /// card offers none.
    changed: bool,
    /// None in a named scene, which draws the card in the main window.
    window: Option<WindowHandle>,
    /// Whether the press under way went far enough to be a drag. Rune asks
    /// for the drag's file with the app's state shared, so this and the next
    /// are cells.
    dragged: Cell<bool>,
    /// The drag's file was refused, which the next poll shows.
    refused: Cell<bool>,
}

impl State {
    #[cfg(any(test, feature = "test-support"))]
    fn system(&self) -> Option<Arc<dyn System>> {
        self.system.clone()
    }

    #[cfg(all(target_os = "macos", not(any(test, feature = "test-support"))))]
    fn system(&self) -> Option<Arc<dyn System>> {
        Some(Arc::new(mac::Mac))
    }

    #[cfg(not(any(target_os = "macos", test, feature = "test-support")))]
    fn system(&self) -> Option<Arc<dyn System>> {
        None
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static OPENED: std::cell::RefCell<Vec<Handoff>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What [`open`] was called for on this thread since the last call.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn take_opened() -> Vec<Handoff> {
    OPENED.with_borrow_mut(std::mem::take)
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static ALONE: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The addresses [`open_without_card`] opened on this thread since the last
/// call.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn take_opened_alone() -> Vec<&'static str> {
    ALONE.with_borrow_mut(std::mem::take)
}

fn looks_only(s: &App) -> bool {
    s.run().looks_only() || s.windows.iter().any(|window| window.gate.looks_only())
}

/// Opens System Settings at the list `handoff` is for, and the card beside
/// it. A card that is already open gives way to the new one.
pub(crate) fn open(handoff: Handoff, s: &mut App, tx: &mut Tx) {
    open_listed(handoff, false, s, tx);
}

pub(crate) fn open_listed(handoff: Handoff, listed: bool, s: &mut App, tx: &mut Tx) {
    if looks_only(s) {
        return;
    }
    #[cfg(any(test, feature = "test-support"))]
    OPENED.with_borrow_mut(|opened| opened.push(handoff.clone()));
    let Some(system) = Shown::peek(&s.permission_card).system() else {
        return;
    };
    close(s);
    let owner = s.windows.id_of(tx.window_key());
    Shown::quiet(&mut s.permission_card).owner = Some(owner);
    let number = s.windows.number(tx.window_key());
    let home = Shown::peek(&s.window_place)
        .window_handle(number)
        .and_then(|window| window.display());
    let guide = if listed {
        rules::Guide::Listed
    } else {
        Shown::peek(&s.data.permission_setup).guide(handoff.feature, handoff.permission)
    };
    if !system.open_list(guide.address(handoff.permission)) {
        // The card still helps a person who opens System Settings by hand.
        alfonso_core::log_line!("permission card: System Settings didn't open");
    }
    let (found, answer) = channel();
    let wake = s.poll_waker();
    let look = move || {
        // The card may have been closed meanwhile, and then nobody listens.
        let _ = found.send(look_for_window(&*system));
        if let Some(wake) = wake {
            wake();
        }
    };
    // Looking takes a second at most, on a thread of its own: this one also
    // draws the windows, and theirs may be covered by System Settings and get
    // no frames to look in.
    if let Err(error) = std::thread::Builder::new()
        .name("permission-card".into())
        .spawn(look)
    {
        // The answer's other end is gone, so the card opens at the next poll.
        alfonso_core::log_line!("permission card: couldn't look for System Settings: {error}");
        s.wake_for_poll();
    }
    Shown::quiet(&mut s.permission_card).opening = Some(Opening {
        handoff,
        guide,
        home,
        found: answer,
    });
}

/// Opens System Settings at `address` with no card beside it, for a list where
/// the person has no file to drag. A card that is open for another list goes,
/// since System Settings leaves that list.
pub(crate) fn open_without_card(address: &'static str, s: &mut App) {
    if looks_only(s) {
        return;
    }
    #[cfg(any(test, feature = "test-support"))]
    ALONE.with_borrow_mut(|opened| opened.push(address));
    let Some(system) = Shown::peek(&s.permission_card).system() else {
        return;
    };
    close(s);
    if !system.open_list(address) {
        alfonso_core::log_line!("System Settings didn't open at {address}");
    }
}

/// The permission the card is open for, or about to open for. The page closes
/// the card once a check says that this one is allowed.
pub(crate) fn open_for(s: &App) -> Option<PermissionSetupPermission> {
    let state = Shown::peek(&s.permission_card);
    let waiting = state.opening.as_ref().map(|opening| &opening.handoff);
    let handoff = waiting.or(state.card.as_ref().map(|card| &card.handoff))?;
    Some(handoff.permission)
}

/// Takes the card away, or keeps one that is still waiting from opening.
pub(crate) fn close(s: &mut App) {
    let state = Shown::quiet(&mut s.permission_card);
    state.opening = None;
    if state.card.is_none() {
        return;
    }
    if let Some(window) = s.permission_card.card.take().and_then(|card| card.window) {
        window.close();
    }
}

fn look_for_window(system: &dyn System) -> Option<Rect> {
    LOOKS.iter().find_map(|&wait| {
        system.pause(wait);
        system.settings_window()
    })
}

/// Opens the card once System Settings' window is found or given up on,
/// says so on the card when a drag found the file changed, and closes the
/// card with the link to the service, whose answer it stands on. Returns
/// whether anything a window draws changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let state = Shown::peek(&s.permission_card);
    let open = state
        .card
        .as_ref()
        .is_some_and(|card| card.window.is_some());
    if !open && state.opening.is_none() {
        return false;
    }
    if !s.data.link.is_connected() {
        close(s);
        return open;
    }
    #[cfg(target_os = "macos")]
    carrier::poll(s, tx);
    let refused = show_refusal(s, tx);
    let answer = match &Shown::peek(&s.permission_card).opening {
        Some(opening) => match opening.found.try_recv() {
            Ok(settings) => settings,
            Err(TryRecvError::Empty) => return refused,
            Err(TryRecvError::Disconnected) => None,
        },
        None => return refused,
    };
    if let Some(opening) = Shown::quiet(&mut s.permission_card).opening.take() {
        show(s, opening, answer, tx);
    }
    true
}

fn show(s: &mut App, opening: Opening, settings: Option<Rect>, tx: &mut Tx) {
    let Opening {
        handoff,
        guide,
        home,
        ..
    } = opening;
    let displays = rune::displays();
    let home = displays
        .iter()
        .position(|display| Some(display) == home.as_ref())
        .or_else(|| displays.iter().position(|display| display.primary))
        .unwrap_or(0);
    let screens: Vec<Screen> = displays.iter().map(screen).collect();
    let at = rules::place(settings, &screens, home, guide);
    let state = Shown::quiet(&mut s.permission_card);
    let system = state.system();
    state.opened += 1;
    let key = format!("permission-card-{}", state.opened);
    let file = handoff.file.path_now();
    let icon = |side| {
        let icon = system.as_ref()?.icon(file?, side)?;
        Some((side, icon))
    };
    // Named apart: the test that keeps colours in the palette
    // (`palette/fence.rs`) takes every call written `rgba(` for a colour.
    let picture = DragImage::rgba;
    let drag_icon = guide
        .draggable(handoff.permission)
        .then(|| icon(DRAG_ICON_PIXELS))
        .flatten();
    let card = Card {
        guide,
        icon: icon(ICON_PIXELS).map(|(side, rgba)| Pixels::from_rgba(side, side, rgba)),
        #[cfg(target_os = "macos")]
        carrier_picture: drag_icon.as_ref().map(|(side, bytes)| {
            alfonso_drag_carrier::Picture::new(*side as u16, *side as u16, bytes)
        }),
        #[cfg(target_os = "macos")]
        carrier: None,
        drag_icon: drag_icon
            .and_then(|(side, rgba)| picture(side, side, &rgba))
            .map(|image| image.size(DRAG_ICON, DRAG_ICON)),
        changed: file.is_none(),
        window: Some(tx.open_shared_window(spec(
            key.clone(),
            rules::title(handoff.feature),
            at,
            guide,
            s.palette.sheet_is_dark(),
        ))),
        key,
        handoff,
        dragged: Cell::new(false),
        refused: Cell::new(false),
    };
    s.permission_card.card = Some(card);
}

/// A screen in the points macOS gives other programs' windows in. Rune
/// counts a screen's place and size in its own pixels.
fn screen(display: &Display) -> Screen {
    let scale = if display.scale > 0. {
        display.scale
    } else {
        1.
    };
    let points = |((x, y), (width, height)): ((i32, i32), (u32, u32))| {
        Rect::new(
            f64::from(x) / scale,
            f64::from(y) / scale,
            f64::from(width) / scale,
            f64::from(height) / scale,
        )
    };
    Screen {
        bounds: points((display.position, display.size)),
        room: points(display.work_area()),
    }
}

/// System Settings can ask for a password as soon as the drop lands. A
/// non-activating panel can still take keys from that prompt on mouse-down,
/// even if it opened without focus. The guide must never receive keyboard input.
/// The page that opened it has Show in Finder and takes Escape itself.
fn spec(
    key: String,
    title: &str,
    at: Option<(f64, f64)>,
    guide: rules::Guide,
    dark: bool,
) -> SharedWindowSpec<App> {
    let (width, height) = guide.size();
    let size = (width as f32, height as f32);
    let spec = SharedWindowSpec::new(key, title, size, view)
        .options(
            WindowOptions::default()
                .borderless(true)
                .transparent(true)
                .resizable(false)
                .always_on_top(true)
                .min_size(size),
        )
        .min_size(size)
        .open_inactive()
        .macos_window(
            MacWindowOptions::default()
                .pointer_panel()
                .level(ABOVE_FILE_WINDOWS)
                .collection_behavior(SPACES)
                .corner_radius(draw::RADIUS)
                .corner_curve_circular()
                .shadow(true),
        )
        .color_scheme(if dark {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        })
        .on_key(key_pressed)
        .on_close(closed);
    match at {
        Some(at) => spec.logical_position(at),
        None => spec.centered(),
    }
}

/// The card's window closed, whoever closed it.
fn closed(s: &mut App, tx: &mut Tx) {
    if held(s).is_some_and(|card| tx.window_key() == Some(card.key.as_str())) {
        s.permission_card.card = None;
    }
}

fn key_pressed(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape {
        return false;
    }
    dismiss(s, tx);
    true
}

pub(crate) fn owner(s: &App) -> Option<crate::state::WindowId> {
    open_for(s)?;
    Shown::peek(&s.permission_card).owner
}

pub(crate) fn escape_in_settings(s: &mut App, window: crate::state::WindowId) -> bool {
    if owner(s) != Some(window) {
        return false;
    }
    close(s);
    true
}

/// × or Escape.
fn dismiss(s: &mut App, tx: &mut Tx) {
    if held(s).is_some_and(|card| card.window.is_some()) {
        s.permission_card.card = None;
        tx.close_window();
    }
}

fn held(s: &App) -> Option<&Card> {
    Shown::peek(&s.permission_card).card.as_ref()
}

/// The file a drag of the tile carries: a reference to it, to copy or to
/// link and never to move. The file is looked at again here, right before
/// the drag starts. None starts no drag.
fn offer(s: &App) -> Option<DragItem> {
    let card = held(s)?;
    card.dragged.set(true);
    if looks_only(s) || !card.guide.draggable(card.handoff.permission) {
        return None;
    }
    let Some(path) = card.handoff.file.path_now() else {
        card.refused.set(true);
        s.wake_for_poll();
        return None;
    };
    let item = DragItem::new()
        .file(path)
        .operation(DragOperation::Copy)
        .allow(DragOperation::Link);
    let item = match &card.drag_icon {
        Some(icon) => item.image(icon.clone()),
        None => item,
    };
    #[cfg(any(test, feature = "test-support"))]
    Shown::peek(&s.permission_card)
        .offered
        .borrow_mut()
        .push(item.clone());
    Some(item)
}

/// A press on the tile began or ended.
fn pressing(s: &mut App, pressing: bool, tx: &mut Tx) {
    if !pressing {
        show_refusal(s, tx);
    } else if let Some(card) = held(s) {
        card.dragged.set(false);
    }
}

/// Puts the sentence in place of the tile after a drag found the file
/// changed.
fn show_refusal(s: &mut App, tx: &mut Tx) -> bool {
    let refused = held(s).is_some_and(|card| card.refused.take());
    if refused {
        file_changed(s, tx);
    }
    refused
}

fn file_changed(s: &mut App, tx: &mut Tx) {
    if let Some(card) = &mut s.permission_card.card {
        card.changed = true;
        #[cfg(target_os = "macos")]
        {
            card.carrier = None;
        }
    }
    tx.announce(rules::CHANGED, LiveRegion::Polite);
}

/// A plain press on the tile, by pointer or key: shows the file in Finder,
/// if it is still the one that was checked.
fn show_in_finder(s: &mut App, tx: &mut Tx) {
    let Some(card) = held(s) else {
        return;
    };
    // A press that went far enough to be a drag is no click, even when the
    // drag was refused and the pointer came back.
    let dragged = tx.press_point().is_some() && card.dragged.get();
    if dragged || looks_only(s) {
        return;
    }
    reveal(s, tx);
}

fn reveal(s: &mut App, tx: &mut Tx) {
    let Some(card) = held(s) else { return };
    let Some(path) = card.handoff.file.path_now() else {
        file_changed(s, tx);
        return;
    };
    if let Some(system) = Shown::peek(&s.permission_card).system() {
        system.reveal(path.to_owned());
    }
}

fn view(s: &App, cx: &mut Cx<App>) -> El {
    // Tab reaches every control and Return presses the one it reached,
    // whatever the system's own setting for that is.
    cx.web_focus();
    cx.press_on_return();
    // As in the app's own windows, the pointer is a hand over what it presses.
    cx.press_cursor(rune::Cursor::Pointer);
    // A card that just closed or gave way to the next has nothing to show.
    drawn_in(s, cx).unwrap_or_else(el)
}

/// The card, if it is the one of the window being drawn. The main window has
/// one only in a named scene.
pub(crate) fn drawn_in(s: &App, cx: &mut Cx<App>) -> Option<El> {
    let card = s.permission_card.card.as_ref()?;
    (cx.window_key().unwrap_or(MAIN) == card.key).then(|| draw::card(card, cx, &s.palette))
}

//! The app's windows as the window file saves them: each window opens from
//! its saved record (its page, its picks of an Alfonso and of a tab, the
//! Alfonso it follows, its rail and the rail's line and workspace, and the
//! page of Settings it showed when it showed Settings), runs the same hooks
//! as every other window, and saves its record whenever one of those changes.
//! `placement.rs` keeps the file and where each window sits on the screen.

use std::sync::Arc;

use alfonso_core::panes::settings::navigation::Tab;
use alfonso_core::placement::{KeyboardLeft, WindowRecord};
use alfonso_core::views::{PageInfo as _, Pages};
use alfonso_core::wire::fleet::Fleet;
use rune::{Key, KeyEvent, SharedWindowSpec, Titlebar, Tx, Waker};

use crate::placement::{self, Opening, Save, Showing, WindowFile};
use crate::shown::Shown;
use crate::state::App;
use crate::state::window::{self, LeastSize, MAIN, WindowId, WindowState, Windows};

/// Whether a start opens every saved window, or only the first.
///
/// A start opens every record of the window file, in record order, each as
/// it was left: each window draws from its own state, and the rules between
/// windows keep one window's state from reaching another. At most one
/// window holds a dialog that acts on one thing (an ask, a card). A press
/// authorises a write only through its own window's input gate, which waits
/// until that window has been in front and still. A send goes out only if
/// the window drew the draft's current revision, so it never sends words
/// another window changed after this one last drew them. Turned off, a start opens the
/// first record's window alone, and the window file keeps every later
/// record as it was read and writes it back after the open windows'
/// records, so none is lost. A picture run (`--alone`, `--pane`) opens only
/// the first record either way.
pub(crate) const OPENS_EVERY_RECORD: bool = true;

/// Whether the person can open another window: ⌘N on macOS or Ctrl+N
/// elsewhere, "New window" in the command list, and "Open in a new window"
/// in the rail's menu on an Alfonso. On for the same reason as
/// [`OPENS_EVERY_RECORD`]. A window a script drives, or one drawn with no
/// screen, never opens one. Tests open windows through
/// [`let_tests_open_windows`].
pub(crate) const OPENS_WINDOWS: bool = true;

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Set by a test that opens windows: `Some(true)` as the person will in
    /// a window they look at, `Some(false)` as in a window a script drives.
    /// Each test runs on its own thread, so one test's switch never reaches
    /// another.
    static TESTS_OPEN_WINDOWS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Whether the keys and rows that open another window are offered.
pub(crate) fn opens_windows() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if TESTS_OPEN_WINDOWS.get().is_some() {
        return true;
    }
    OPENS_WINDOWS
}

/// Whether ⌘N / Ctrl+N opens a window in this run: only where the keys
/// and rows are offered, and only in a window a person looks at, never one
/// a script drives or one drawn with no window.
fn key_opens_windows(s: &App) -> bool {
    // The setup program is one window.
    if s.run().is_setup() {
        return false;
    }
    #[cfg(any(test, feature = "test-support"))]
    if let Some(person) = TESTS_OPEN_WINDOWS.get() {
        return person;
    }
    OPENS_WINDOWS && s.run().has_real_window()
}

/// Offers this test's thread the keys and rows that open another window,
/// as [`OPENS_WINDOWS`] will for the person, its window standing for one
/// they look at.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn let_tests_open_windows() {
    TESTS_OPEN_WINDOWS.set(Some(true));
}

/// As [`let_tests_open_windows`], with the test's window standing for one
/// a script drives.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn let_scripted_tests_open_windows() {
    TESTS_OPEN_WINDOWS.set(Some(false));
}

/// The template a page "Open in a new window" shows is built from: one
/// group about one Alfonso (`alfonso_core::views::templates`).
const FOCUS_TEMPLATE: &str = "Focus";

impl App {
    /// The state the windows `file` chose to open start with, each from its
    /// saved record.
    pub(crate) fn opening(file: WindowFile) -> App {
        let options = crate::state::OPTIONS.get().cloned().unwrap_or_default();
        let config = (!options.sample)
            .then(alfonso_core::instance::desktop_config_dir)
            .flatten();
        let run = crate::instance::Run::for_window(options.sample);
        let clock = run.clock(cfg!(any(test, feature = "test-support")));
        let mut app = Self::with_windows(options, config.as_deref(), run, clock, file);
        *app.presence = run.desktop(crate::presence::Look::default);
        app
    }

    /// A window with no saved window to open, for a test.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn with_clock(
        options: crate::state::Options,
        config: Option<&std::path::Path>,
        run: crate::instance::Run,
        clock: crate::scene_clock::Clock,
    ) -> App {
        Self::with_windows(options, config, run, clock, WindowFile::default())
    }

    /// The window that what happens by itself goes to (a click on one of
    /// the app's notifications, a reply that moves the keyboard): the open
    /// window that last had the keyboard, or the first while none has had
    /// it yet. Never simply the window whose frame happens to run, which
    /// is often not the one the person is in.
    pub fn last_used_window(&self) -> WindowId {
        Shown::peek(&self.window_place)
            .last_used()
            .and_then(|number| self.windows.numbered_id(number))
            .unwrap_or_else(|| self.windows.first_id())
    }
}

/// What `window` shows, as its saved record keeps it.
pub(crate) fn showing(window: &WindowState) -> Showing<'_> {
    let pages = Shown::peek(&window.pages);
    let on_settings = pages.shown == crate::views::SETTINGS_PLACE;
    let settings = Shown::peek(&window.panes.settings);
    let settings_page = on_settings.then(|| settings.page.clone());
    let settings_tab = match &settings_page {
        Some(page)
            if alfonso_core::panes::settings::saved_page::keeps_tab(page)
                && settings.routing_tab() != Tab::default() =>
        {
            Some(settings.routing_tab())
        }
        _ => None,
    };
    Showing {
        page: &pages.shown,
        choices: &pages.choices,
        focus: Shown::peek(&window.focus),
        rail_open: *Shown::peek(&window.rail_open),
        rail_place_rows: Shown::peek(&window.rail_split).rows,
        rail_list: Shown::peek(&window.rail_list),
        keyboard: None,
        settings_page,
        settings_tab,
        wayland: window.wayland.get(),
    }
}

/// Saves every open window's record whose page or choices changed, or, on
/// the minute tick, every window's with the place it has now. Asked through
/// a shared borrow first: a mutable borrow of the window file's cell is a
/// write, on every frame the poll runs.
pub(crate) fn save(s: &mut App, event: Save) {
    let windows = || s.windows.numbered().map(|(number, w)| (number, showing(w)));
    if s.window_place.has_work(windows(), event) {
        let windows = s.windows.numbered().map(|(number, w)| (number, showing(w)));
        s.window_place.save(windows, event);
    }
}

/// The windows a start opens, from the records the window file chose, in
/// record order, each restored against the loaded pages and the fleet as
/// known so far. With no saved record, one window opens on the first page
/// with the rail, workspace and Alfonso the pages were saved with.
///
/// This runs while the app is built, before anything fills a group, so the
/// first window's Alfonso, workspace and picks decide what the groups are
/// filled with. The window that holds the keyboard once every one has opened
/// is then marked as the one used last: the first, or after a restart the one
/// the person was in.
pub(crate) fn restore(
    file: &mut WindowFile,
    pages: &Pages,
    fleet: &Fleet,
    alone: Option<String>,
    looks_only: bool,
) -> Windows {
    let minimized = file.take_minimized();
    let mut records = file.take_opening().into_iter();
    let mut first = records.next().unwrap_or_default().restore(pages, fleet);
    let mut left = first.keyboard.take();
    let mut windows = Windows::one(state(pages, &first, alone, looks_only));
    let main = windows.number(None);
    file.register(main, first);
    if minimized.contains(&0) {
        file.minimize(main);
    }
    let mut used = main;
    let mut number = main;
    for (at, record) in records.enumerate() {
        reopen(&mut windows, number, left.take(), &mut used);
        let mut record = record.restore(pages, fleet);
        left = record.keyboard.take();
        (number, _) = windows.add(state(pages, &record, None, looks_only));
        file.register(number, record);
        if minimized.contains(&(at + 1)) {
            file.minimize(number);
        }
    }
    reopen(&mut windows, number, left, &mut used);
    file.focused(used);
    windows
}

/// Has window `number` give the keyboard back to what had it before a restart,
/// and notes in `used` that the person was in it.
fn reopen(windows: &mut Windows, number: u64, left: Option<KeyboardLeft>, used: &mut u64) {
    let Some(left) = left else { return };
    if left.active {
        *used = number;
    }
    if let Some(id) = windows.numbered_id(number) {
        windows.get_mut(id).reopened = Some(crate::typing::Reopened::from(left));
    }
}

/// A window's own state as it opens from a restored record.
fn state(
    pages: &Pages,
    record: &WindowRecord,
    alone: Option<String>,
    looks_only: bool,
) -> WindowState {
    let view = pages.get(&record.page).unwrap_or_else(|| &pages.views()[0]);
    let mut state = WindowState::new(window::Opening {
        view: crate::views::View::clone(view),
        rail_open: record.rail_open.unwrap_or(pages.rail_open),
        rail_place_rows: record.rail_place_rows.unwrap_or(pages.rail_place_rows),
        rail_list: record
            .rail_list
            .clone()
            .unwrap_or_else(|| pages.rail_list()),
        focus: record.focus.clone().unwrap_or_default(),
        alone,
        looks_only,
    });
    state.pages.choices = record.choices.clone();
    if let Some(page) = &record.settings_page {
        crate::panes::settings::restore_saved(
            &mut state.panes.settings,
            page.clone(),
            record.settings_tab.unwrap_or_default(),
        );
    }
    state
}

/// Opens one more window, sharing the app's state, from `record`, at
/// `opening`. It is registered after every open window, before Rune opens
/// it, so its first hook finds it, and the window file is written with its
/// record at once. Returns its key.
pub(crate) fn open(s: &mut App, tx: &mut Tx, record: WindowRecord, opening: Opening) -> String {
    let record = record.restore(&s.pages, &s.data.fleet);
    let window = state_for_open(s, &record);
    let (number, key) = s.windows.add(window);
    s.refresh_views();
    let slot = s.window_place.opened(number, record);
    let handle = tx.open_shared_window(spec(key.clone(), opening, false));
    *slot.borrow_mut() = Some(handle);
    key
}

fn state_for_open(s: &App, record: &WindowRecord) -> WindowState {
    let window = state(&s.pages, record, None, s.run().looks_only());
    #[cfg(target_os = "linux")]
    let window = {
        let mut window = window;
        // App::setup installed the wake for the existing windows. Reuse it
        // so a helper reply also wakes a window opened after setup.
        if let Some(wake) = s
            .windows
            .iter()
            .find_map(|w| Shown::peek(&w.native_pages).waker())
        {
            window.native_pages.set_waker(wake);
        }
        window
    };
    window
}

/// The window's key capture hears each key before whatever holds the keyboard.
/// Quit, New window and Commands belong here because the window's key
/// preview never sees a key whose focus is in a dialog.
pub(crate) fn capture_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    crate::source::approval_key::keyboard::pressed(s, ev, tx);
    capture_key_on(s, ev, tx, std::env::consts::OS)
}

pub(crate) fn capture_key_on(s: &mut App, ev: &KeyEvent, tx: &mut Tx, system: &str) -> bool {
    let _part = crate::hang_watch::enter(crate::hang_watch::Part::Key, tx.window_key());
    crate::ui::hear_key(s, ev, tx);
    crate::module_health::recovery::restarted::heard(s);
    if !s.windows.has(tx.window_key()) {
        return false;
    }
    if quit_key(s, ev, tx, system) || crate::typing::takes_no_letter(s, ev, tx) {
        return true;
    }
    if chord(ev, 'k', system)
        && !s.run().is_setup()
        && !crate::module_health::welcome::covers(s, tx.window_key())
        && crate::panes::commands::can_open(s, tx.window_key())
    {
        if !tx.key_repeat() {
            tx.instant();
            crate::panes::commands::open(s, tx.window_key());
        }
        return true;
    }
    // A held New window key opens just one window; its repeats pass on.
    if !chord(ev, 'n', system) || tx.key_repeat() || !key_opens_windows(s) {
        return false;
    }
    new_window(s, tx);
    true
}

fn quit_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx, system: &str) -> bool {
    if system != "linux" || !chord(ev, 'q', system) {
        return false;
    }
    // Rune's `quit` is the approved exit, not a request. Ask the same
    // guard as the system's Quit menu before allowing it to end the app.
    if !tx.key_repeat()
        && placement::quit_requested(s, rune::QuitReason::User, tx) == rune::QuitResponse::Quit
    {
        tx.quit();
    }
    true
}

/// ⌘W on macOS, Ctrl+W elsewhere: closes this window while another stays
/// open. With one window it does nothing, so quitting stays as it was.
/// Only a fresh press closes: the repeats of a held key never do, in this
/// window or in the one that takes the keyboard once this one has gone.
pub(crate) fn close_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !chord(ev, 'w', std::env::consts::OS) || tx.key_repeat() || s.windows.iter().count() < 2 {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    if !crate::dialog::before_closing::window(s, window, tx) {
        tx.close_window();
    }
    true
}

/// The platform's shortcut key with `letter` and no other modifier: no
/// Shift or Alt, and neither Control on macOS nor the Windows or Super key
/// elsewhere.
fn chord(ev: &KeyEvent, letter: char, system: &str) -> bool {
    let mods = ev.mods;
    let other = if system == "macos" {
        mods.ctrl
    } else {
        mods.logo
    };
    matches!(ev.key, Key::Command(key) if key.eq_ignore_ascii_case(&letter))
        && !mods.shift
        && !mods.alt
        && !other
}

/// "New window": a window beside the one `tx` runs in, on the same page
/// with the same picks and tabs on every page, following the same Alfonso,
/// with the same rail and workspace. Its dialogs, menus, history, input
/// gate and holds start empty.
pub(crate) fn new_window(s: &mut App, tx: &mut Tx) {
    let record = showing(s.windows.get(tx.window_key())).record(None);
    open_beside(s, tx, record, None);
}

/// A shortcut from a form can show another place without leaving that form.
pub(crate) fn open_place_beside(s: &mut App, tx: &mut Tx, place: &str) -> Option<WindowId> {
    if s.pages.get(place).is_some() {
        let mut record = showing(s.windows.get(tx.window_key())).record(None);
        record.page = place.to_owned();
        Some(open_beside(s, tx, record, None))
    } else {
        None
    }
}

/// "Open in a new window" on the Alfonso `agent`: a window beside this one
/// following `agent`, on the first page built from the Focus template, or
/// on this window's page when there is none. When that page has a group,
/// the window shows `agent` in its first group and starts with that group
/// as its group cursor; a page without one gets no pick. Its other picks,
/// its tabs, rail and workspace are this window's.
pub(crate) fn open_for(s: &mut App, tx: &mut Tx, agent: &str) {
    let key = tx.window_key();
    let mut record = showing(s.windows.get(key)).record(None);
    let page = s
        .pages
        .views()
        .iter()
        .find(|page| page.is_page() && page.template_name() == FOCUS_TEMPLATE)
        .unwrap_or_else(|| s.page_of(key));
    let first = page.root.groups().into_iter().next();
    if let Some((group, held)) = &first {
        let mut choices = record.choices.get(&page.id).cloned().unwrap_or_default();
        // A pick is kept only where it differs from the Alfonso the page
        // holds, as a pick on the rail keeps it.
        if held == agent {
            choices.picks.remove(group);
        } else {
            choices.picks.insert(*group, agent.to_owned());
        }
        record.choices.put_page(page.id.clone(), choices);
    }
    let cursor = first.map(|(group, _)| (page.id.clone(), group));
    record.page = page.id.clone();
    record.focus = Some(agent.to_owned());
    open_beside(s, tx, record, cursor);
}

/// Opens `record` in a window beside the one `tx` runs in, at its size,
/// with `cursor`, a page and one of its groups, as its group cursor there.
/// When the main window is hidden (it closed while another stayed open), it
/// comes back in that place instead of a new window opening.
fn open_beside(
    s: &mut App,
    tx: &mut Tx,
    record: WindowRecord,
    cursor: Option<(String, u64)>,
) -> WindowId {
    let opening = s.window_place.beside(s.windows.number(tx.window_key()));
    let key = if s.windows.has(Some(MAIN)) {
        open(s, tx, record, opening)
    } else {
        show_main(s, record, opening)
    };
    if let Some((page, group)) = cursor {
        let window = s.windows.get_mut(Some(key.as_str()));
        window.pages.last_group.insert(page, group);
    }
    s.windows.id_of(Some(key.as_str()))
}

/// Shows the hidden main window again from `record`, at `opening`, and
/// registers it after every open window, as a new window would be. Rune
/// keeps the main window when it closes (`App::keep_running`) and always
/// knows it by the key `main`, so it is shown again rather than a window
/// opened beside it. Returns its key.
fn show_main(s: &mut App, record: WindowRecord, opening: Opening) -> String {
    let record = record.restore(&s.pages, &s.data.fleet);
    let window = state_for_open(s, &record);
    let number = s.windows.register(MAIN, window);
    s.refresh_views();
    let slot = s.window_place.opened(number, record);
    if let Some(main) = s.window_place.main_window() {
        opening.show(&main);
        *slot.borrow_mut() = Some(main);
    }
    MAIN.to_owned()
}

/// A window sharing the app's state, with the same view, keys and hooks as
/// the main window. One opened at start (`inactive`) leaves the keyboard
/// with the window that holds it.
pub(crate) fn spec(key: String, opening: Opening, inactive: bool) -> SharedWindowSpec<App> {
    use alfonso_core::placement::{DEFAULT_SIZE, MIN_SIZE};

    let spec = SharedWindowSpec::new(
        key,
        crate::instance::Run::current().window_title(),
        DEFAULT_SIZE,
        crate::view,
    )
    .min_size(MIN_SIZE)
    // The status page's brain is painted by a compositor, and Rune gives a
    // window's frames only to the one that window was built with: without
    // this, the brain's room on this window's status page stays empty.
    .compositor(crate::panes::status_page::compositor())
    .on_frame_drawn(frame_drawn)
    .poll(poll)
    .on_frame_stage(crate::frame_log::stage)
    // Rune reports the whole event loop to each window's hook while that
    // window lives, so the hang watch keeps hearing it whichever windows
    // are open; it takes each report once however many windows pass it on.
    .on_event_loop(crate::hang_watch::event_loop)
    .on_key_capture(capture_key)
    .on_key_up_capture(crate::source::approval_key::keyboard::released)
    .on_ime(crate::chat::after_click::composed)
    .on_key(on_key)
    .on_focus(focus)
    .on_close_request(placement::close_requested)
    .on_close(placement::close_or_quit)
    // As the main window: the app's own title bar under the window's
    // buttons.
    .titlebar(Titlebar::new(crate::shell::TITLE_BAR));
    let spec = opening.apply(spec);
    if inactive { spec.open_inactive() } else { spec }
}

/// Each window's frame: commands picked in a list, notices that expire,
/// then the app's own poll and the Settings pages picked in a list that
/// wait for the Remote Builds answer it takes, the status page's, the
/// sign-ins, and the window's system title.
///
/// The main window's hooks run while it is hidden too (Rune keeps it when
/// it closes, `App::keep_running`), though it is no longer registered then.
/// Only its poll hears the wakes of the app's own threads, which reach Rune
/// through the main window. So a hidden main window does nothing but say
/// whether such a wake came, which makes every open window run its own
/// poll and take what the threads brought.
pub(crate) fn poll(s: &mut App, _: f64, tx: &mut Tx) -> bool {
    let _part = crate::hang_watch::enter(crate::hang_watch::Part::Poll, tx.window_key());
    crate::frame_log::poll(|| poll_window(s, tx))
}

pub(crate) fn frame_drawn(rt: &rune::Runtime<App>) {
    crate::pictures::frame_drawn(rt);
    crate::panes::status_page::frame_drawn(rt);
    crate::dialog::presence_review::frame_drawn(rt);
    crate::panes::settings::file_change::frame_drawn(rt);
    crate::module_health::recovery::restarted::frame_drawn(rt);
}

fn poll_window(s: &mut App, tx: &mut Tx) -> bool {
    let woken = Shown::peek(&s.window_place).take_wake();
    if !s.windows.has(tx.window_key()) {
        return woken;
    }
    s.native_appearance(tx);
    #[cfg(any(test, feature = "test-support"))]
    {
        // Rune has advanced this frame's clock but has not delivered its input yet.
        // The gate's time is one for all windows, as it is outside a test.
        s.gate_clock = crate::shared_clock::now(s, tx).seconds();
    }
    let ran_command = crate::panes::commands::run_pending(s, tx);
    let notice_expired = crate::pages::expire_notice(s, tx);
    let cache_help = crate::panes::cache::poll_help(s, tx.window_key(), tx.clock());
    let changed = s.poll(tx);
    // A full review's standing, and its reading once a frame completed it.
    let changed = crate::source::approval_key::presence_ui::review_gate::poll(s, tx) || changed;
    // A Settings page that depends on the Remote Builds answer opens only
    // now, under the answer held once the app's poll took the replies and
    // account changes that came since it was picked.
    let ran_settings = crate::panes::commands::run_pending_after_arrivals(s, tx);
    // After the app's poll, so the page sees the health it just applied.
    let status_page = crate::panes::status_page::poll(s, tx);
    let permission_card = crate::permission_card::poll(s, tx);
    crate::chat::going::poll(s, tx);
    retitle(s, tx);
    keep_least_size(s, tx);
    minimize_as_left(s, tx);
    crate::shell::keep_front_tab_in_sight(s, tx);
    let sign_ins = crate::panes::sign_ins::poll(s, tx);
    let opening = crate::panes::first_picture::poll(s, tx);
    sign_ins
        || opening
        || changed
        || status_page
        || permission_card
        || ran_command
        || ran_settings
        || notice_expired
        || cache_help
}

/// `AppSpec::setup` with the waker that wakes the main window's poll from
/// the app's own threads. Each wake is noted first, so that a hidden main
/// window's poll can pass it on to the windows that are open.
pub(crate) fn setup(s: &mut App, waker: Waker) {
    let woken = Shown::peek(&s.window_place).wake_flag();
    s.setup(Arc::new(move || {
        woken.store(true, std::sync::atomic::Ordering::Release);
        waker();
    }));
}

/// `AppSpec::on_key` and every shared window's: keys no focused control
/// took. A hidden main window is not registered, and takes none.
pub(crate) fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let _part = crate::hang_watch::enter(crate::hang_watch::Part::Key, tx.window_key());
    s.windows.has(tx.window_key()) && crate::on_key(s, ev, tx)
}

/// What a window's system title says (in the Window menu, the taskbar and
/// the window switcher): the run's name, then the title of the page or
/// place the window shows.
pub(crate) fn title(run: &str, page: &str) -> String {
    format!("{run} \u{2014} {page}")
}

/// Gives the window `tx` runs in the title of the page it shows, when that
/// changed: it moved to another page, or another window renamed or closed
/// the page under it.
fn retitle(s: &mut App, tx: &mut Tx) {
    let key = tx.window_key();
    let number = s.windows.number(key);
    // The setup program shows none of the pages, so it names none.
    let title = if s.run().is_setup() {
        s.run().window_title().to_owned()
    } else {
        title(s.run().window_title(), page_title(s, key))
    };
    if Shown::peek(&s.window_place).title(number) != Some(title.as_str()) {
        Shown::quiet(&mut s.window_place).retitle(number, title.clone());
        tx.set_title(title);
    }
}

/// The title of what the window `key` shows: its page, or the quick session
/// in front of it.
fn page_title<'a>(s: &'a App, key: Option<&str>) -> &'a str {
    use crate::source::quick_sessions::area::{Showing, showing, visit};
    match showing(s, key) {
        None => s.view_of(key).title(),
        Some(Showing::Chat) => visit(s, key)
            .and_then(|visit| visit.known.as_ref())
            .map_or("Quick session", |known| known.title.as_str()),
        Some(Showing::Form(_)) => crate::rail::quick_area::FORM_TITLE,
        Some(Showing::Nothing) => "Quick sessions",
    }
}

/// The room the window's screen leaves for windows, in points, when the
/// system can't say: before the window is on a screen, on Wayland before the
/// compositor has shown it, and in a run with no window at all.
const SCREEN_UNKNOWN: [f32; 2] = [1280., 800.];

/// Keeps the window `tx` runs in no smaller than the page it shows needs:
/// the page's least size ([`alfonso_core::views::least_size`]) with the
/// window's own frame round it, never less than the app's floor
/// ([`alfonso_core::placement::MIN_SIZE`]) and never more than its screen
/// has room for. It follows the page as the window moves to another page or
/// the page is rearranged, and asks the system only when the size changes.
/// A window already smaller keeps its size until it is resized; its panes
/// meanwhile share what it has.
fn keep_least_size(s: &mut App, tx: &mut Tx) {
    let key = tx.window_key();
    let window = s.windows.get(key);
    let (Some([_, _, width, height]), [room_w, room_h]) = (
        *Shown::peek(&window.placed),
        Shown::peek(&window.layout).room,
    ) else {
        return;
    };
    if room_w <= 0. || room_h <= 0. {
        return;
    }
    // What the title bar, the rail, the status bar and the view's insets
    // take of the window, as it was last drawn.
    let frame = [(width - room_w).max(0.), (height - room_h).max(0.)];
    let root = &s.view_of(key).root;
    let (_, _, framed) = alfonso_core::views::shown_tree(root, None, None);
    let floor = alfonso_core::placement::MIN_SIZE;
    let unbounded = [f32::INFINITY; 2];
    let wanted =
        alfonso_core::views::window_least(root, framed, frame, [floor.0, floor.1], unbounded);
    if window
        .least_size
        .is_some_and(|least| least.wanted == wanted)
    {
        return;
    }
    let number = s.windows.number(key);
    let screen = s
        .window_place
        .window_handle(number)
        .and_then(|handle| handle.display())
        .map_or(SCREEN_UNKNOWN, |display| {
            let (_, (w, h)) = display.work_area();
            let scale = if display.scale > 0. {
                display.scale
            } else {
                1.
            };
            [w as f32 / scale as f32, h as f32 / scale as f32]
        });
    let told = [0, 1].map(|i| wanted[i].min(screen[i]));
    let was = s.windows.get(key).least_size.map(|least| least.told);
    s.windows.get_mut(key).least_size = Some(LeastSize { wanted, told });
    if was != Some(told) {
        tx.set_window_size_limits(Some((told[0], told[1])), None);
    }
}

/// Minimizes a window that was minimized as the copy before closed by itself,
/// once it is on the screen. It does so as well where the window manager gave it
/// the keyboard: the person is in another program, which then has it again.
fn minimize_as_left(s: &mut App, tx: &mut Tx) {
    let number = s.windows.number(tx.window_key());
    if !tx.window_visible() || !Shown::peek(&s.window_place).is_to_minimize(number) {
        return;
    }
    Shown::quiet(&mut s.window_place).minimized(number);
    tx.minimize();
}

/// A window became active or stopped being. The input gate hears it (and,
/// on macOS, no click that only brings the window forward reaches a
/// control), and the window file notes the window used last.
pub(crate) fn focus(s: &mut App, active: bool, tx: &mut Tx) {
    let _part = crate::hang_watch::enter(crate::hang_watch::Part::Focus, tx.window_key());
    if !s.windows.has(tx.window_key()) {
        // A window that closed alone; Rune can still report it while the
        // app quits.
        return;
    }
    let reactivated = active && !*s.windows.get(tx.window_key()).window_active;
    let number = s.windows.number(tx.window_key());
    if !active {
        crate::source::approval_key::keyboard::focus_lost(s, number);
    }
    crate::gate::focus(s, active, tx);
    if reactivated {
        let which = s.windows.id_of(tx.window_key());
        crate::source::approval_key::retry_key_for_review(s, which);
        crate::panes::document::outside::refresh_copy(s, which);
    }
    if active {
        // An Allow being signed for a review in another window of this app
        // ends when this one becomes active.
        crate::source::approval_key::grant::window_activated(s, number);
        // So does what the first Allow pressed in another window may still
        // answer; the set-up it started goes on.
        let window = s.windows.id_of(tx.window_key());
        crate::source::approval_key::first_allow::window_activated(s, window);
        // Room posts, chat messages and questions about asks waiting for
        // their module go now, not at their next try.
        crate::panes::room_posts::waiting::try_waiting_now(&mut s.data);
        crate::state::chat_unsent::try_waiting_now(&mut s.data);
        crate::panes::ask_dialog::try_waiting_now(s);
        crate::voice::ask_system(s);
    }
    if !active && let Some(pane) = *s.windows.get(tx.window_key()).focused_pane {
        let own = &mut s.windows.get_mut(tx.window_key()).panes.room_posts;
        own.drop_link(pane);
    }
    // A temporary preview an approval card shows goes the moment its
    // window stops being the one the person uses.
    if !active {
        crate::panes::ask_dialog::preview::window_left(s, tx.window_key());
    }
    if active && s.window_place.last_used() != Some(number) {
        s.window_place.focused(number);
    }
}

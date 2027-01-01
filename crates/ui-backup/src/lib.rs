//! The Backup & Restore place: how the account's backups stand, with Pause
//! or Resume; a restore or export running above the page; the restore points
//! of every computer, and one opened to what it holds; and on the right the
//! storage, the computers, recent runs and the Recovery card. What each part
//! says is core's (`alfonso_core::panes::backup`); what was read is
//! `source::backup`'s, shared by every window. Each window keeps its own
//! cursor and the restore point it opened.
//!
//! Every write goes through the input gate: Pause and Resume, the dialog's
//! Restore…, a running job's Cancel, the boxes' deletion, export and
//! storage limit (in `boxes`), the Recovery card's move (in `recovery`), and
//! turning on backup and stopping that (in `setup`), each once per press.

use std::cell::Cell;
use std::rc::Rc;

use alfonso_core::panes::backup::{
    self as rules,
    contents::{self, Contents, Part as ModulePart},
    jobs::{self, Action},
};
use alfonso_core::wire::backup::{self as wire, Child, Entry, Place, RestorePoint};
use rune::{Key, KeyEvent, Mods, TextEdit, Tx, WakeKey};

use alfonso_desktop::Scene;
use alfonso_desktop::area::{AreaPane, AreaState, Step};
use alfonso_desktop::panes::Drawn;
use alfonso_desktop::shared_clock;
use alfonso_desktop::shown::Shown;
use alfonso_desktop::source::backup::{self as source, Wanted};
use alfonso_desktop::state::window::WindowState;
use alfonso_desktop::state::{App, InWindow, Which, WindowId};
use alfonso_desktop::ui::open_failure::SlotChange;
use alfonso_desktop::views::Component;

pub(crate) mod boxes;
mod cannot_ask;
pub(crate) mod dialog;
mod draw;
mod recovery;
mod removal;
mod replacement;
pub(crate) mod scenes;
pub(crate) mod setup;
pub(crate) mod stops;
#[cfg(test)]
mod tests;

pub use cannot_ask::CAN_ASK_AGAIN;

/// Each window's one wake for the next read that failed and goes again. Any
/// number no other wake in the window uses.
const WAKE: WakeKey = WakeKey::new(0x4241_434B_5550_5245);

/// What one window keeps of the place: the restore point the list's cursor
/// is on, the one opened and where in it, the row inside it, and the boxes
/// it has open.
#[derive(Default)]
pub(crate) struct View {
    replacement: Option<replacement::Page>,
    pub pick: Option<(String, u64)>,
    pub open: Option<Place>,
    pub(crate) module_parts: bool,
    hovered_part: Option<(u64, usize)>,
    focused_part: Option<(u64, usize)>,
    /// The restore point opened, as the list gave it. The list starts over
    /// after a backup, and then an older point isn't on its first page.
    opened: Option<RestorePoint>,
    pub row: usize,
    /// The box open in the left card: deleting or exporting the restore
    /// point opened, or deleting a computer's older restore points.
    pub boxed: Option<boxes::Boxed>,
    /// An export that was refused, which stays visible when its old box goes
    /// away.
    export_problem: Option<source::Writing>,
    /// The storage limit's field while it is open, with what is typed.
    pub limit: Option<TextEdit>,
    /// The path and line left by a Show press on the job card that failed.
    pub(crate) open_failure: alfonso_desktop::ui::open_failure::Slot,
    /// The ended restore whose damaged files show what their check found, by
    /// its job. Another job starts with that hidden.
    job_details: Option<String>,
    /// What this window picked on the card that turns on backup.
    setup_choice: setup::Choice,
    recovery_lock_not_me: Option<alfonso_core::panes::backup::recovery::LockQuestion>,
    /// Whether the last rows of the list, and of what is open, were in
    /// sight at the last draw, so the poll reads the next page.
    pub(crate) sight: Rc<Sight>,
}

#[derive(Default)]
pub(crate) struct Sight {
    pub points_end: Cell<bool>,
    pub open_end: Cell<bool>,
}

/// The place's own state in one window, as the window keeps it for this area
/// ([`alfonso_desktop::area::AreaState`]).
#[derive(Default)]
pub struct State {
    view: Shown<View>,
}

impl AreaState for State {
    // A line about a folder the page couldn't open belongs to the page that
    // showed the button, and must not be waiting on a later visit.
    fn leave_view(&mut self) {
        Shown::apply(&mut self.view, |view| {
            let cleared_recovery = view.recovery_lock_not_me.take().is_some();
            view.open_failure.clear() || cleared_recovery
        });
    }

    #[cfg(test)]
    fn cell_versions(&self, touch: bool) -> Vec<alfonso_desktop::shown_fields::CellVersion> {
        alfonso_desktop::shown_fields::snapshot!(State, self, touch, view).into()
    }
}

/// The page, for the program's table of areas.
pub const PANE: AreaPane = AreaPane {
    component: Component::Backup,
    draw: pane,
    opening_ready: Some(opening_ready),
    key,
    hints,
    stops: stops::of,
    own_arrows: |pane, tx| tx.focus_within(&boxes::spans_key(pane)),
    keeps_tab: |s, window| own(s, window).replacement.is_some() || shows_setup(s, window),
};

pub const SCENES: &[Scene] = scenes::SCENES;

/// The reads and answers of the place, and its dialog that closes once
/// its restore has started.
pub const POLL: Step = Step {
    name: "panes::backup::poll",
    run: |s, tx| poll(s, tx) | dialog::poll(s, tx),
};

pub fn new_state() -> Box<dyn AreaState> {
    Box::new(State::default())
}

pub(crate) fn own(s: &App, which: impl Which) -> &View {
    &s.windows.get(which).of::<State>().view
}

/// [`own`], to change: whatever draws it is built again.
fn own_mut(s: &mut App, which: impl Which) -> &mut Shown<View> {
    &mut s.windows.get_mut(which).of_mut::<State>().view
}

/// Whether Backup shows setup controls instead of only its usual pane stops.
pub(crate) fn shows_setup(s: &App, which: impl Which) -> bool {
    let window = s.windows.id_of(which);
    let held = &s.data.backup;
    let visible = setup::local_setup(s).is_some()
        || setup::enrollment(s).is_some()
        || held
            .peers
            .values()
            .any(|peer| peer.standing.unfinished().is_some());
    visible
        && s.shown_panes(window)
            .iter()
            .any(|(_, component)| *component == Component::Backup)
}

fn page_ready(s: &App) -> bool {
    s.data.backup.page_ready()
}

fn opening_ready(s: &App, _: WindowId) -> bool {
    let held = &s.data.backup;
    // The overview carries the local backup and enrollment state. If it
    // selects a setup card, only that card's answers matter; otherwise the
    // first page of restore points and the three side cards must be ready.
    !held.setup_reading()
        && (held.overview_failure.is_some()
            || held.overview_damage.is_some()
            || (held.overview.is_some() && (setup::local_face(s).is_some() || page_ready(s))))
}

fn account_maximum(s: &App) -> Option<u64> {
    s.data.backup.usage.as_ref()?.max_quota_bytes
}

/// The control names the input gate knows the place's writes by.
pub(crate) const PAUSE: &str = "backup-pause";
pub(crate) const CANCEL: &str = "backup-cancel";
pub(crate) const MOVE: &str = "backup-recovery-move";
pub(crate) const FINISH_REMOVAL: &str = "backup-finish-removal";

/// The rows of a place inside a restore point.
pub(crate) enum Rows<'a> {
    Entries(Contents<'a>),
    Parts(Vec<ModulePart<'a>>),
    Children(&'a [Child]),
}

impl Rows<'_> {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Entries(rows) => rows.other.len() + usize::from(!rows.parts.is_empty()),
            Self::Parts(rows) => rows.len(),
            Self::Children(rows) => rows.len(),
        }
    }
}

/// What place `place` holds, as read so far.
pub(crate) fn rows<'a>(s: &'a App, place: &Place, module_parts: bool) -> Rows<'a> {
    let listing = s.data.backup.listing(place);
    match &place.entry {
        None => {
            let entries: &[Entry] = listing
                .filter(|listing| listing.read && listing.next.is_none())
                .map_or(&[], |listing| &listing.entries);
            let grouped = contents::group(entries, |id| module_name(s, id));
            if module_parts {
                Rows::Parts(grouped.parts)
            } else {
                Rows::Entries(grouped)
            }
        }
        Some(_) => Rows::Children(listing.map_or(&[][..], |listing| &listing.children)),
    }
}

/// The restore points in the order the list draws them.
pub(crate) fn ordered(s: &App) -> Vec<&RestorePoint> {
    let held = &s.data.backup;
    let Some(points) = held.points.as_deref() else {
        return Vec::new();
    };
    let (now, zone) = (s.shown_now(), s.zone());
    let groups = rules::groups(points, held.computers.as_deref(), now, zone);
    rules::order(&groups)
}

/// The restore point `place` is inside: from the list, or, while the list
/// goes on past what was read of it, as window `which` opened it.
pub(crate) fn point_of<'a>(
    s: &'a App,
    which: impl Which,
    place: &Place,
) -> Option<&'a RestorePoint> {
    let held = &s.data.backup;
    let inside = |point: &&RestorePoint| {
        point.computer == place.computer && point.generation == place.generation
    };
    let opened = own(s, which).opened.as_ref();
    held.points
        .iter()
        .flatten()
        .find(inside)
        .or_else(|| opened.filter(|_| !held.points_whole).filter(inside))
        .filter(|point| point.manifest_id == place.manifest_id)
}

/// The account's computers, each under the label every page has for it.
fn computers(s: &App) -> Option<Vec<wire::Computer>> {
    let listed = s.data.backup.computers.as_deref()?;
    Some(rules::named(listed, &s.data.machines()))
}

/// A module's plain name, as the catalog of modules gives it.
pub(crate) fn module_name(s: &App, id: &str) -> Option<String> {
    s.data
        .module_name(id)
        .or_else(|| alfonso_core::module_names::plain(id))
        .map(str::to_owned)
}

/// What every window wants read.
fn wanted(s: &App) -> Wanted {
    let mut wanted = Wanted::default();
    for window in s.windows.ids() {
        wanted.dialog |= (s.windows.get(window).dialog.as_ref())
            .is_some_and(|dialog| dialog.as_area::<setup::Opened>().is_some());
        let shows = s
            .shown_panes(window)
            .iter()
            .any(|(_, component)| *component == Component::Backup);
        if !shows {
            continue;
        }
        wanted.visible = true;
        let own = own(s, window);
        wanted.more_points |= own.open.is_none() && own.sight.points_end.get();
        if let Some(place) = &own.open {
            wanted.places.push((
                place.clone(),
                place.entry.is_none() || own.sight.open_end.get(),
            ));
        }
    }
    wanted
}

/// Starts the reads the windows want and applies what arrived. It wakes this
/// window when a read that failed goes again, and when the 30-second pause
/// after a "no" ends.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let wanted = wanted(s);
    let visible = wanted.visible;
    let now = shared_clock::now(s, tx);
    let (changed, due) = source::poll(s, wanted, now.seconds());
    tx.wake_at_key(WAKE, now.wake(due.unwrap_or(f64::INFINITY)));
    let changed = changed | leave_changed(s) | boxes::follow(s, visible);
    source::decline_pause_poll(s, tx) | changed
}

/// Goes back to the list when the open restore point was replaced or a
/// deletion took it. A generation alone doesn't name the same backup.
fn leave_changed(s: &mut App) -> bool {
    let mut left = false;
    for window in s.windows.ids() {
        let held = &s.data.backup;
        let changed = own(s, window).opened.as_ref().is_some_and(|opened| {
            if held.changed_points.contains(&Place::of(opened)) {
                return true;
            }
            let listed = held.points.iter().flatten().find(|point| {
                point.computer == opened.computer && point.generation == opened.generation
            });
            match listed {
                Some(point) => point.manifest_id != opened.manifest_id,
                None => (held.delete.as_ref()).is_some_and(|deleting| deleting.took(opened)),
            }
        });
        if changed {
            let state = own(s, window);
            let export_problem = match (&state.opened, &state.boxed) {
                (Some(point), Some(boxes::Boxed::Export { dir, .. })) => {
                    let point = Place::of(point);
                    held.export
                        .as_ref()
                        .filter(|writing| writing.about == source::export_about(&point, dir))
                        .filter(|writing| writing.failure.is_some())
                        .cloned()
                }
                _ => None,
            };
            let state = own_mut(s, window);
            state.open = None;
            state.module_parts = false;
            state.hovered_part = None;
            state.focused_part = None;
            state.opened = None;
            state.row = 0;
            state.boxed = None;
            state.export_problem = export_problem;
            left = true;
        }
    }
    left
}

pub(crate) fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    Some(Drawn {
        body: draw::page(s, pane),
        count: None,
        bare: true,
        trailing: None,
        recessed: true,
        column: None,
    })
}

/// The keys the status bar names.
pub(crate) fn hints(s: &InWindow) -> alfonso_core::pane_keys::Hints {
    if own(s, s.id()).replacement.is_some() {
        return &[];
    }
    rules::hints(
        own(s, s.id()).open.is_some(),
        s.data.backup.overview.as_ref(),
        s.zone(),
    )
}

/// Moves the cursor in the list or in what is open by `by` rows.
fn step(s: &mut App, which: impl Which, by: isize) -> bool {
    let window = s.windows.id_of(which);
    if let Some(place) = own(s, window).open.clone() {
        let len = rows(s, &place, own(s, window).module_parts).len();
        if len == 0 {
            return false;
        }
        let row = own(s, window).row.saturating_add_signed(by).min(len - 1);
        if row != own(s, window).row {
            own_mut(s, window).row = row;
        }
        return true;
    }
    let order = ordered(s);
    if order.is_empty() {
        return false;
    }
    let at = own(s, window)
        .pick
        .as_ref()
        .and_then(|(computer, generation)| {
            order
                .iter()
                .position(|point| &point.computer == computer && point.generation == *generation)
        });
    let next = at
        .unwrap_or(0)
        .saturating_add_signed(by)
        .min(order.len() - 1);
    let pick = (order[next].computer.clone(), order[next].generation);
    if own(s, window).pick.as_ref() != Some(&pick) {
        own_mut(s, window).pick = Some(pick);
    }
    true
}

/// Opens restore point `point` in window `which`: what it holds is read.
pub(crate) fn open_point(s: &mut App, which: impl Which, computer: &str, generation: u64) {
    let Some(point) = s
        .data
        .backup
        .points
        .iter()
        .flatten()
        .find(|point| point.computer == computer && point.generation == generation)
    else {
        return;
    };
    let (place, point) = (Place::of(point), point.clone());
    source::opens(s, &place);
    let state = own_mut(s, which);
    state.pick = Some((computer.to_owned(), generation));
    state.open = Some(place);
    state.module_parts = false;
    state.hovered_part = None;
    state.focused_part = None;
    state.opened = Some(point);
    state.row = 0;
    state.boxed = None;
    s.wake_for_poll();
}

/// Opens row `at` of what is open, when it is a part or a folder.
pub(crate) fn open_row(s: &mut App, which: impl Which, at: usize) {
    let Some(place) = own(s, which).open.clone() else {
        return;
    };
    let name = match rows(s, &place, own(s, which).module_parts) {
        Rows::Entries(entries) if !entries.parts.is_empty() && at == 0 => {
            let state = own_mut(s, which);
            state.module_parts = true;
            state.row = 0;
            state.boxed = None;
            return;
        }
        Rows::Entries(entries) => dialog::entry_at(&entries, at)
            .filter(|entry| rules::opens(entry.kind))
            .map(|entry| entry.entry.clone()),
        Rows::Parts(_) => None,
        Rows::Children(children) => children
            .get(at)
            .filter(|child| rules::child_opens(child.kind))
            .map(|child| child.name.clone()),
    };
    let inside = name.map(|name| place.down(&name));
    if let Some(inside) = &inside {
        source::opens(s, inside);
    }
    let state = own_mut(s, which);
    state.row = at;
    if inside.is_some() {
        state.open = inside;
        state.row = 0;
        // A restore point's boxes stand at its top only.
        state.boxed = None;
        s.wake_for_poll();
    }
}

/// Goes one level up from what is open: to the folder above, the restore
/// point's top, or the list. False on the list itself.
pub(crate) fn back(s: &mut App, which: impl Which) -> bool {
    if own(s, which).replacement.is_some() {
        own_mut(s, which).replacement = None;
        return true;
    }
    let Some(place) = own(s, which).open.clone() else {
        return false;
    };
    let state = own_mut(s, which);
    if state.module_parts {
        state.module_parts = false;
        state.hovered_part = None;
        state.focused_part = None;
        state.row = 0;
        return true;
    }
    state.open = place.up();
    if state.open.is_none() {
        state.opened = None;
    }
    state.row = 0;
    state.boxed = None;
    true
}

/// A press of Pause backups or Resume backups, or of p: the one the head
/// shows now, once, if the input gate lets the press through.
pub(crate) fn toggle_pressed(s: &mut App, tx: &mut Tx) {
    let overview = s.data.backup.overview.as_ref();
    let Some(overview) = overview.filter(|overview| rules::is_on(overview)) else {
        return;
    };
    let paused = rules::head(overview, 0, s.zone()).paused;
    let (action, operation) = if paused {
        (Action::Resume, wire::resume_operation())
    } else {
        (Action::Pause, wire::pause_operation())
    };
    if !source::can_call(s) || !s.allows(PAUSE, &operation, tx) {
        return;
    }
    source::toggle(s, action);
}

/// A press of the running job's Cancel, once, if the input gate lets it
/// through.
pub(crate) fn cancel_pressed(s: &mut App, tx: &mut Tx) {
    let Some(job) = s.data.backup.job.as_ref().filter(|job| !job.ended()) else {
        return;
    };
    let operation = job.kind.cancel_operation(&job.id);
    if !source::can_call(s) || !s.allows(CANCEL, &operation, tx) {
        return;
    }
    source::cancel(s);
}

/// Opens the folder the ended job's files went into, in the system's file
/// manager, off the window's thread. A window a script drives opens nothing.
pub(crate) fn show_folder(s: &mut App, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).looks_only() {
        return;
    }
    let Some(folder) = s
        .data
        .backup
        .job
        .as_ref()
        .and_then(|job| job.folder.clone())
    else {
        return;
    };
    let window = s.windows.id_of(tx.window_key());
    alfonso_desktop::ui::open_failure::start(
        s,
        window,
        alfonso_desktop::ui::open_failure::Target::Area(change_open_failure),
        alfonso_desktop::ui::open_failure::Action::OpenFolder,
        std::path::PathBuf::from(folder),
        "backup: show the restored folder",
    );
}

/// Changes what a failed Show press left in the window `w`.
fn change_open_failure(w: &mut WindowState, change: &mut SlotChange<'_>) -> bool {
    let mut changed = false;
    Shown::apply(&mut w.of_mut::<State>().view, |view| {
        changed = change(&mut view.open_failure);
        changed
    });
    changed
}

pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let window = tx.window_key();
    if own(s, window).replacement.is_some() {
        // The file list and its pause and restore commands are not visible.
        return ev.key == Key::Escape && !tx.key_repeat() && back(s, window);
    }
    let letter = match &ev.key {
        Key::Text(text) => text.as_str(),
        _ => "",
    };
    let open = own(s, window).open.is_some();
    match ev.key {
        Key::Up | Key::Down => {
            let moved = step(s, window, if ev.key == Key::Up { -1 } else { 1 });
            // From a button the arrows take the keyboard back to the rows, so
            // that Return then opens the row and doesn't press the button.
            let rows = alfonso_desktop::holder::pane_key(pane);
            if moved && !tx.text_focused() && tx.focused() != Some(rows.as_str()) {
                alfonso_desktop::ui::focus(tx, rows);
            }
            moved
        }
        Key::Enter if !tx.key_repeat() => {
            if open {
                let row = own(s, window).row;
                open_row(s, window, row);
            } else if let Some((computer, generation)) = draw::cursor(s, s.windows.id_of(window)) {
                open_point(s, window, &computer, generation);
            } else {
                return false;
            }
            true
        }
        Key::Escape if boxes::any_shown(s, window) => {
            boxes::close(s, pane, tx);
            true
        }
        Key::Escape => back(s, window),
        _ if letter == "r" && open && !tx.key_repeat() => {
            let row = own(s, window).row;
            dialog::open(s, pane, row, tx);
            true
        }
        _ if letter == "p" && !open && !tx.key_repeat() => {
            toggle_pressed(s, tx);
            true
        }
        _ => false,
    }
}

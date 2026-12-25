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
    jobs::{self, Action, Button as JobButton},
};
use alfonso_core::wire::backup::{self as wire, Child, Entry, Place, RestorePoint};
use rune::{Key, KeyEvent, Mods, TextEdit, Tx, WakeKey};

use super::Drawn;
use crate::dialog::Dialog;
use crate::source::backup::{self as source, Wanted};
use crate::state::{App, InWindow, Which};
use crate::views::Component;

pub(crate) mod boxes;
pub(crate) mod dialog;
mod draw;
mod recovery;
pub(crate) mod scenes;
pub(crate) mod setup;
#[cfg(test)]
mod tests;

/// Each window's one wake for the next read that failed and goes again. Any
/// number no other wake in the window uses.
const WAKE: WakeKey = WakeKey::new(0x4241_434B_5550_5245);

/// What one window keeps of the place: the restore point the list's cursor
/// is on, the one opened and where in it, the row inside it, and the boxes
/// it has open.
#[derive(Default)]
pub(crate) struct State {
    pub pick: Option<(String, u64)>,
    pub open: Option<Place>,
    pub row: usize,
    /// The box open in the left card: deleting or exporting the restore
    /// point opened, or deleting a computer's older restore points.
    pub boxed: Option<boxes::Boxed>,
    /// The storage limit's field while it is open, with what is typed.
    pub limit: Option<TextEdit>,
    /// The path and line left by a Show press on the job card that failed.
    pub(crate) open_failure: crate::ui::open_failure::Slot,
    /// The ended restore whose damaged files show what their check found, by
    /// its job. Another job starts with that hidden.
    job_details: Option<String>,
    /// What this window picked on the card that turns on backup.
    setup_choice: setup::Choice,
    /// Whether the last rows of the list, and of what is open, were in
    /// sight at the last draw, so the poll reads the next page.
    pub(crate) sight: Rc<Sight>,
}

#[derive(Default)]
pub(crate) struct Sight {
    pub points_end: Cell<bool>,
    pub open_end: Cell<bool>,
}

pub(crate) fn own(s: &App, which: impl Which) -> &State {
    &s.windows.get(which).panes.backup
}

/// Whether Backup shows setup controls instead of only its usual pane stops.
pub(crate) fn shows_setup(s: &App, which: impl Which) -> bool {
    let window = s.windows.id_of(which);
    let held = &s.data.backup;
    let visible = held.setup.unfinished().is_some()
        || held
            .peers
            .values()
            .any(|peer| peer.standing.unfinished().is_some());
    visible
        && s.shown_panes(window)
            .iter()
            .any(|(_, component)| *component == Component::Backup)
}

/// The control names the input gate knows the place's writes by.
pub(crate) const PAUSE: &str = "backup-pause";
pub(crate) const CANCEL: &str = "backup-cancel";
pub(crate) const MOVE: &str = "backup-recovery-move";

/// The rows of a place inside a restore point.
pub(crate) enum Rows<'a> {
    Entries(&'a [Entry]),
    Children(&'a [Child]),
}

impl Rows<'_> {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Entries(rows) => rows.len(),
            Self::Children(rows) => rows.len(),
        }
    }
}

/// What place `place` holds, as read so far.
pub(crate) fn rows<'a>(s: &'a App, place: &Place) -> Rows<'a> {
    let listing = s.data.backup.listing(place);
    match &place.entry {
        None => Rows::Entries(listing.map_or(&[][..], |listing| &listing.entries)),
        Some(_) => Rows::Children(listing.map_or(&[][..], |listing| &listing.children)),
    }
}

/// The restore points in the order the list draws them.
pub(crate) fn ordered(s: &App) -> Vec<&RestorePoint> {
    let held = &s.data.backup;
    let Some(points) = held.points.as_deref() else {
        return Vec::new();
    };
    let (now, zone) = (s.fleet_model().now, s.zone());
    let groups = rules::groups(points, held.computers.as_deref(), now, zone);
    rules::order(&groups)
}

/// The restore point `place` is inside.
pub(crate) fn point_of<'a>(s: &'a App, place: &Place) -> Option<&'a RestorePoint> {
    s.data
        .backup
        .points
        .iter()
        .flatten()
        .find(|point| point.computer == place.computer && point.generation == place.generation)
}

/// A module's plain name, as the catalog of modules gives it.
pub(crate) fn module_name(s: &App, id: &str) -> Option<String> {
    s.data.module_names.display_name(id).map(str::to_owned)
}

/// What every window wants read.
fn wanted(s: &App) -> Wanted {
    let mut wanted = Wanted::default();
    for window in s.windows.ids() {
        wanted.dialog |= matches!(&*s.windows.get(window).dialog, Some(Dialog::BackupSetup(_)));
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
            wanted
                .places
                .push((place.clone(), own.sight.open_end.get()));
        }
    }
    wanted
}

/// Starts the reads the windows want and applies what arrived.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let wanted = wanted(s);
    let visible = wanted.visible;
    let (changed, due) = source::poll(s, wanted, tx.clock());
    tx.wake_at_key(WAKE, due.unwrap_or(f64::INFINITY));
    changed | boxes::follow(s, visible)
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
        let len = rows(s, &place).len();
        if len == 0 {
            return false;
        }
        let row = own(s, window).row.saturating_add_signed(by).min(len - 1);
        if row != own(s, window).row {
            s.windows.get_mut(window).panes.backup.row = row;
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
        s.windows.get_mut(window).panes.backup.pick = Some(pick);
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
    let place = Place::of(point);
    let state = &mut s.windows.get_mut(which).panes.backup;
    state.pick = Some((computer.to_owned(), generation));
    state.open = Some(place);
    state.row = 0;
    state.boxed = None;
    s.wake_for_poll();
}

/// Opens row `at` of what is open, when it is a part or a folder.
pub(crate) fn open_row(s: &mut App, which: impl Which, at: usize) {
    let Some(place) = own(s, which).open.clone() else {
        return;
    };
    let name = match rows(s, &place) {
        Rows::Entries(entries) => entries
            .get(at)
            .filter(|entry| rules::opens(entry.kind))
            .map(|entry| entry.entry.clone()),
        Rows::Children(children) => children
            .get(at)
            .filter(|child| rules::child_opens(child.kind))
            .map(|child| child.name.clone()),
    };
    let state = &mut s.windows.get_mut(which).panes.backup;
    state.row = at;
    if let Some(name) = name {
        state.open = Some(place.down(&name));
        state.row = 0;
        // A restore point's boxes stand at its top only.
        state.boxed = None;
        s.wake_for_poll();
    }
}

/// Goes one level up from what is open: to the folder above, the restore
/// point's top, or the list. False on the list itself.
pub(crate) fn back(s: &mut App, which: impl Which) -> bool {
    let Some(place) = own(s, which).open.clone() else {
        return false;
    };
    let state = &mut s.windows.get_mut(which).panes.backup;
    state.open = place.up();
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
    if s.windows.get(tx.window_key()).gate.looks_only() {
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
    crate::ui::open_failure::start(
        s,
        window,
        crate::ui::open_failure::Target::BackupFolder,
        crate::ui::open_failure::Action::OpenFolder,
        std::path::PathBuf::from(folder),
        "backup: show the restored folder",
    );
}

/// Tab on the job card while it has more than its buttons, which is Copy for
/// an unopened folder or Show details for damaged files, steps through all of
/// them in reading order. False past either end or from elsewhere on the page,
/// so Tab goes on to the next pane as it does.
pub(crate) fn tab_key(s: &App, pane: u64, back: bool, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(job) = s.data.backup.job.as_ref() else {
        return false;
    };
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
    let line = jobs::line(job, home.as_deref());
    let failure_shown = line.buttons.contains(&JobButton::Show)
        && own(s, window)
            .open_failure
            .failure()
            .is_some_and(|failure| job.folder.as_deref() == Some(failure.path()));
    let details = line.damaged.iter().any(|file| file.detail.is_some());
    if !failure_shown && !details {
        return false;
    }
    let mut stops: Vec<String> = line
        .buttons
        .iter()
        .map(|button| {
            let id = match button {
                JobButton::Cancel => "button:cancel",
                JobButton::Show => "button:show",
                JobButton::Done | JobButton::Close => "button:dismiss",
            };
            format!("backup-{pane}-job-{id}")
        })
        .collect();
    if details {
        stops.push(draw::details_key(pane));
    }
    if failure_shown {
        stops.push("backup-open-failure-copy".into());
    }
    let at = tx
        .focused()
        .and_then(|focused| stops.iter().position(|stop| stop == focused));
    let next = match at {
        Some(at) if back => at.checked_sub(1).and_then(|at| stops.get(at)),
        Some(at) => stops.get(at + 1),
        // From the pane itself, Tab enters the card: a restore can end with
        // damaged files while nothing on the card was pressed yet.
        None if details
            && !back
            && tx.focused() == Some(crate::holder::pane_key(pane).as_str()) =>
        {
            stops.first()
        }
        None => None,
    };
    let Some(next) = next else {
        return false;
    };
    crate::ui::focus(tx, next.clone());
    tx.scroll_into_view(next.clone());
    true
}

pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let window = tx.window_key();
    let letter = match &ev.key {
        Key::Text(text) => text.as_str(),
        _ => "",
    };
    let open = own(s, window).open.is_some();
    match ev.key {
        Key::Up => step(s, window, -1),
        Key::Down => step(s, window, 1),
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

//! Opens a local archive file without giving its password to the restore driver.

use std::path::PathBuf;

use alfonso_core::panes::archive::{self as rules, Suitability};
use alfonso_core::wire::archive::{self as wire, Error, LockReason};
use rune::{TextEdit, Tx};

use crate::shared_clock;
use crate::shown::Shown;
use crate::source::archive_fleet::{self as source, ImportState, Restore, RestoreStart};
use crate::state::{App, Which};

use super::Dialog;

mod draw;
pub(super) use draw::draw;
pub(crate) mod scenes;
#[cfg(test)]
mod tests;

const OPEN: &str = "restore-open-file";
const PASSWORD: &str = "restore-password";
const START: &str = "restore-start";
const CLOSE: &str = "restore-close";
const CANCEL: &str = "restore-cancel";

enum Input {
    File(String),
    Import(String),
}

pub struct Opened {
    input: Input,
    password: TextEdit,
    focus_password: bool,
}

impl Opened {
    /// Whether a password is typed that opened no file yet.
    pub(super) fn holds_changes(&self) -> bool {
        !self.password.text.is_empty()
    }

    fn new(input: Input) -> Self {
        Self {
            input,
            password: TextEdit::default().secure(),
            focus_password: true,
        }
    }
}

fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    let Dialog::Restore(opened) = s.windows.get(which).dialog.as_ref()? else {
        return None;
    };
    Some(opened)
}

fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    opened(s, which)?;
    let Dialog::Restore(opened) = s.windows.get_mut(which).dialog.as_mut().unwrap() else {
        unreachable!()
    };
    Some(opened)
}

fn is_restore(dialog: &Dialog) -> bool {
    matches!(dialog, Dialog::Restore(_))
}

/// The dialog in the window `which`, also under another one, where it goes
/// on following its file.
fn held(s: &App, which: impl Which) -> Option<&Opened> {
    match s.dialog_in(which, is_restore)? {
        Dialog::Restore(opened) => Some(opened),
        _ => None,
    }
}

fn held_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.dialog_in_mut(which, is_restore)? {
        Dialog::Restore(opened) => Some(opened),
        _ => None,
    }
}

pub(crate) fn drop_cannot_ask_refusal(s: &mut App, window: crate::state::WindowId) -> bool {
    let Some(Input::File(file)) = held(s, window).map(|opened| &opened.input) else {
        return false;
    };
    let file = file.clone();
    let before = crate::shown::write_stamp();
    crate::shown::Shown::apply(&mut s.data.archive_fleet, |held| {
        held.clear_cannot_ask(&file)
    });
    crate::shown::write_stamp() != before
}

fn ensure_restore(s: &mut App, file: wire::File) {
    if s.data.archive_fleet.restores.contains_key(&file.archive_id) {
        return;
    }
    let place = s
        .model
        .agents
        .iter()
        .filter_map(|agent| agent.place.as_ref())
        .find(|place| place.is_archived() && place.archive_id.as_deref() == Some(&file.archive_id));
    let restore = Restore::new(file, place);
    s.data
        .archive_fleet
        .restores
        .insert(restore.file.archive_id.clone(), restore);
}

pub(crate) fn open_card(s: &mut App, file: &str, tx: &mut Tx) {
    let Some(row) = source::local_file(s, file).cloned() else {
        return;
    };
    ensure_restore(s, row);
    s.open_dialog(
        tx.window_key(),
        Dialog::Restore(Box::new(Opened::new(Input::File(file.into())))),
    );
    tx.instant();
}

pub(crate) fn open_import(s: &mut App, which: impl Which, path: PathBuf) {
    if s.windows.get(which).gate.looks_only() {
        return;
    }
    let key = source::begin_import(s, path);
    s.open_dialog(
        which,
        Dialog::Restore(Box::new(Opened::new(Input::Import(key)))),
    );
    s.wake_for_poll();
}

pub(super) fn leave(s: &mut App, which: impl Which) {
    let Some(opened) = opened(s, which) else {
        return;
    };
    let (import, key) = match &opened.input {
        Input::Import(key) => (true, key.clone()),
        Input::File(file) => (false, file.clone()),
    };
    if import {
        Shown::apply(&mut s.data.archive_fleet, |state| {
            if !state
                .import
                .as_ref()
                .is_some_and(|import| import.key == key)
            {
                return false;
            }
            state.import = None;
            true
        });
    } else {
        source::leave(s, &key);
    }
}

/// Each window's one wake for the next read of an archive list that failed.
/// Any number no other wake in the window uses.
const WAKE: rune::WakeKey = rune::WakeKey::new(0x4152_4348_4956_4553);

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let before = Shown::version(&s.data.archive_fleet);
    let id = held(s, tx.window_key()).map(|opened| match &opened.input {
        Input::File(file) => file.clone(),
        Input::Import(_) => String::new(),
    });
    let now = shared_clock::now(s, tx);
    let due = source::poll(s, id.as_deref(), now.seconds());
    tx.wake_at_key(WAKE, now.wake(due.unwrap_or(f64::INFINITY)));
    let changed = Shown::version(&s.data.archive_fleet) != before;
    let on_top = opened(s, tx.window_key()).is_some();
    let Some(opened) = held(s, tx.window_key()) else {
        return changed;
    };
    if let Input::Import(key) = &opened.input {
        let Some(import) = s
            .data
            .archive_fleet
            .import
            .as_ref()
            .filter(|import| import.key == *key)
        else {
            return changed;
        };
        let ImportState::Imported(added) = &import.state else {
            return changed;
        };
        let Some(file) = source::local_file(s, &added.archive_id).cloned() else {
            return changed;
        };
        let id = file.archive_id.clone();
        ensure_restore(s, file);
        s.data.archive_fleet.import = None;
        held_mut(s, tx.window_key()).unwrap().input = Input::File(id);
        tx.instant();
        return true;
    }
    let Some(restore) = id
        .as_deref()
        .and_then(|id| s.data.archive_fleet.restores.get(id))
    else {
        return changed;
    };
    if on_top && password_needed(restore) && opened.focus_password {
        opened_mut(s, tx.window_key()).unwrap().focus_password = false;
        crate::ui::focus_when_shown(tx, PASSWORD);
        tx.instant();
        return true;
    }
    if !password_needed(restore) && !opened.focus_password {
        let opened = held_mut(s, tx.window_key()).unwrap();
        opened.password = TextEdit::default().secure();
        opened.focus_password = true;
        tx.instant();
        return true;
    }
    changed
}

fn password_needed(restore: &Restore) -> bool {
    matches!(restore.start, RestoreStart::Ready)
        && restore.file.locked
        && restore.file.protection == wire::Protection::Password
        && matches!(restore.file.reason, None | Some(LockReason::Password))
        && restore.label.is_none()
}

fn old(s: &App, restore: &Restore) -> bool {
    restore.file.spent
        || source::local_file(s, &restore.file.archive_id).is_some_and(|file| file.spent)
        || matches!(&restore.error, Some(Error::Refused(r)) if r.code == "archive_superseded")
        || restore
            .label
            .as_ref()
            .and_then(|label| s.agent(&label.agent_id))
            .and_then(|agent| agent.place.as_ref())
            .is_some_and(|place| {
                place.is_archived() && place.archive_id.as_deref() != Some(&restore.file.archive_id)
            })
}

fn local_target<'a>(s: &App, restore: &'a Restore) -> Option<&'a wire::Target> {
    let Some(Ok(targets)) = &restore.targets else {
        return None;
    };
    let mut here = s
        .model
        .agents
        .iter()
        .filter_map(|agent| agent.place.as_ref())
        .filter(|place| !place.stale && place.status == "held_here")
        .filter_map(|place| place.holder_box.as_deref());
    let local = here.next().filter(|local| here.all(|id| id == *local))?;
    targets.targets.iter().find(|target| target.box_id == local)
}

fn target(s: &App, restore: &Restore) -> Suitability {
    local_target(s, restore).map_or(Suitability::Unknown, rules::suitability)
}

fn can_start(s: &App, restore: &Restore) -> bool {
    restore.label.is_some()
        && restore.targets.is_some()
        && !old(s, restore)
        && local_target(s, restore).is_none_or(|target| target.can_take)
        && matches!(
            restore.start,
            RestoreStart::Ready | RestoreStart::Unanswered(_)
        )
        && source::local_file(s, &restore.file.archive_id).is_some()
}

fn start(s: &mut App, tx: &mut Tx) {
    let Some(Opened {
        input: Input::File(id),
        ..
    }) = opened(s, tx.window_key())
    else {
        return;
    };
    let Some(restore) = s
        .data
        .archive_fleet
        .restores
        .get(id)
        .filter(|restore| can_start(s, restore))
    else {
        return;
    };
    let file = id.clone();
    let agent = restore.label.as_ref().unwrap().agent_id.clone();
    if s.allows(START, &wire::restore_operation(&agent, &file), tx) {
        source::start(s, file, agent);
        tx.instant();
    }
}

fn check_again(s: &mut App, tx: &mut Tx) {
    let Some(Opened {
        input: Input::File(file),
        ..
    }) = opened(s, tx.window_key())
    else {
        return;
    };
    let file = file.to_owned();
    if let Some(restore) = s.data.archive_fleet.restores.get_mut(&file)
        && let RestoreStart::Unread(retry) = &restore.start
    {
        restore.start = RestoreStart::Finding(retry.clone());
        tx.instant();
    }
}

fn cancel(s: &mut App, tx: &mut Tx, shown_file: &str, shown_cut: &str) {
    let Some(Opened {
        input: Input::File(file),
        ..
    }) = opened(s, tx.window_key())
    else {
        return;
    };
    let Some(RestoreStart::Tracking(track)) = s
        .data
        .archive_fleet
        .restores
        .get(file)
        .map(|restore| &restore.start)
    else {
        return;
    };
    if file != shown_file || track.progress.cut_id != shown_cut || !track.can_cancel() {
        return;
    }
    let operation = wire::Kind::Restore.cancel_operation(&track.progress.cut_id);
    let file = file.to_owned();
    if s.allows(CANCEL, &operation, tx) {
        source::cancel(s, file);
        tx.instant();
    }
}

fn open_file(s: &mut App, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    match &opened.input {
        Input::File(file) => {
            if opened.password.text.is_empty()
                || !s
                    .data
                    .archive_fleet
                    .restores
                    .get(file)
                    .is_some_and(|restore| password_needed(restore) && !restore.opening)
            {
                return;
            }
            let file = file.clone();
            if s.allows(OPEN, &wire::open_file_operation(&file), tx) {
                let opened = opened_mut(s, tx.window_key()).unwrap();
                let password = wire::Password::typed(opened.password.text.clone());
                source::open_file(s, file, password);
                crate::ui::focus_when_shown(tx, PASSWORD);
                tx.instant();
            }
        }
        Input::Import(key) => {
            let Some(import) = s
                .data
                .archive_fleet
                .import
                .as_ref()
                .filter(|import| import.key == *key)
            else {
                return;
            };
            let ImportState::Ready { candidate, .. } = &import.state else {
                return;
            };
            let operation = candidate.operation.clone();
            let key = key.clone();
            if s.allows(OPEN, &operation, tx) {
                source::upload(s, &key);
                tx.instant();
            }
        }
    }
}

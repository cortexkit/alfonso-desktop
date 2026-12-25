//! Choosing the new Alfonso's creature on the hire form: Change… beside
//! Another avatar, or a press on the creature, opens the creature picker an
//! Alfonso's details change its avatar with, in the Avatar row. Use this
//! avatar puts the candidate on the form and Cancel, or Esc, leaves the
//! form's as it was; nothing is sent until Hire. While the picker is open
//! Hire is off, so a press never sends a creature other than the one the
//! person is looking at.

use alfonso_core::panes::details_dialog as rules;
use rune::{KeyEvent, LiveRegion, Mods, Tx};

use super::{Opened, Page, editable, opened, opened_mut};
use crate::creatures::avatar_kind;
use crate::dialog::avatar_picker::{self as shared, Actions, Choosing, Keys};
use crate::state::{App, Which, WindowId};

/// The keys of the picker's parts on the hire form.
pub(in crate::dialog) const KEYS: Keys = Keys {
    prefix: "hire-picker",
    randomize: "hire-picker-randomize",
    cancel: "hire-picker-cancel",
    use_it: "hire-picker-use",
};

/// Change… in the Avatar row, which opens the picker.
pub(crate) const CHANGE: &str = "hire-change-avatar";

pub(super) const ACTIONS: Actions = Actions {
    pick,
    randomize,
    recall,
    cancel,
    use_it,
};

fn choosing_mut(s: &mut App, which: impl Which) -> Option<&mut Choosing> {
    opened_mut(s, which)?.choosing.as_deref_mut()
}

fn can_choose(s: &App, which: impl Which) -> bool {
    editable(s, which)
        .is_some_and(|opened| matches!(opened.page, Page::Form) && opened.choosing.is_some())
}

fn same_picker(s: &App, which: WindowId, opening: &str, picker: u64) -> bool {
    editable(s, which).is_some_and(|opened| {
        matches!(opened.page, Page::Form)
            && opened.choosing.is_some()
            && opened.opening() == opening
            && opened.picker_opening == picker
    })
}

/// The picker over the creature the form shows, from the form itself.
pub(super) fn open(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(present) = editable(s, which)
        .filter(|opened| matches!(opened.page, Page::Form) && opened.choosing.is_none())
        .and_then(|opened| opened.form.avatar().cloned())
    else {
        return;
    };
    let Some(choosing) = Choosing::open(&present) else {
        return;
    };
    let first = choosing.first();
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    opened.picker_opening += 1;
    opened.choosing = Some(Box::new(choosing));
    s.wake_for_poll();
    crate::ui::focus_when_shown(tx, KEYS.tile(first));
    KEYS.reveal(tx);
    tx.instant();
}

fn pick(s: &mut App, at: usize, tx: &mut Tx) {
    if can_choose(s, tx.window_key())
        && choosing_mut(s, tx.window_key()).is_some_and(|choosing| choosing.picker.pick(at))
    {
        changed(s, tx);
    }
}

fn randomize(s: &mut App, tx: &mut Tx) {
    if can_choose(s, tx.window_key())
        && choosing_mut(s, tx.window_key()).is_some_and(Choosing::randomize)
    {
        changed(s, tx);
    }
}

fn recall(s: &mut App, at: usize, tx: &mut Tx) {
    if can_choose(s, tx.window_key())
        && choosing_mut(s, tx.window_key()).is_some_and(|choosing| choosing.picker.recall(at))
    {
        changed(s, tx);
    }
}

/// The candidate changed: a screen reader hears its type, and its
/// pictures are drawn.
fn changed(s: &mut App, tx: &mut Tx) {
    KEYS.reveal(tx);
    if let Some(kind) = opened(s, tx.window_key())
        .and_then(|opened| opened.choosing.as_deref())
        .and_then(|choosing| avatar_kind(&choosing.picker.candidate().wire))
    {
        tx.announce(
            format!("{}: {}", rules::AVATAR, kind.label),
            LiveRegion::Polite,
        );
    }
    s.wake_for_poll();
    tx.instant();
}

/// Cancel, or Esc: the form keeps the creature it had.
fn cancel(s: &mut App, tx: &mut Tx) {
    close(s, tx, false);
}

/// Use this avatar: the candidate goes on the form. Nothing is sent.
fn use_it(s: &mut App, tx: &mut Tx) {
    if can_choose(s, tx.window_key()) {
        close(s, tx, true);
    }
}

fn close(s: &mut App, tx: &mut Tx, take: bool) {
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    let Some(choosing) = opened.choosing.take() else {
        return;
    };
    if take
        && let Some(avatar) = choosing.chosen()
        && opened.form.pick_avatar(avatar)
    {
        opened.changed_material();
    }
    crate::ui::focus_when_shown(tx, CHANGE);
    tx.instant();
}

/// The picker's keys while it is open: Esc is Cancel, and Left, Right and
/// R act on it while it holds the keyboard. Returns whether the key was
/// the picker's.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    if opened(s, which).is_none_or(|opened| opened.choosing.is_none()) || ev.mods != Mods::default()
    {
        return false;
    }
    if ev.key == rune::Key::Escape {
        cancel(s, tx);
        return true;
    }
    if !KEYS.holds(tx.focused()) {
        return false;
    }
    if !can_choose(s, which) {
        return false;
    }
    shared::key(
        s,
        ev,
        tx,
        |s, by| {
            opened(s, which)
                .and_then(|opened| opened.choosing.as_deref())
                .and_then(|choosing| choosing.picker.step(by))
        },
        &KEYS,
        ACTIONS,
    )
}

/// Takes the picker's pictures drawn since and starts those it shows now.
/// Returns whether a picture arrived.
pub(super) fn refresh(s: &mut App, which: WindowId) -> bool {
    let Some(update) = opened(s, which)
        .and_then(|form| form.choosing.as_deref())
        .and_then(|picker| picker.update(s.creatures.drawn_scale()))
    else {
        return false;
    };
    let wake = s.poll_waker();
    choosing_mut(s, which).is_some_and(|picker| update(picker, wake))
}

/// A control can be activated after its picker has closed, or the proposal
/// it edits has become stale. Keep both identities with the control.
pub(super) fn guard(opened: &Opened) -> shared::Guard {
    let opening = opened.opening().to_owned();
    let picker = opened.picker_opening;
    std::rc::Rc::new(move |s, tx| {
        s.windows
            .id(tx.window_key())
            .is_some_and(|which| same_picker(s, which, &opening, picker))
    })
}

/// The picker as the Avatar row draws it while open.
pub(super) fn editor(s: &App, opened: &Opened) -> Option<rune::El> {
    let choosing = opened.choosing.as_deref()?;
    Some(shared::editor(
        s,
        shared::Editor {
            prompt: None,
            selectable: false,
            picker: &choosing.picker,
            art: &choosing.art,
            keys: &KEYS,
            actions: ACTIONS,
            guard: Some(guard(opened)),
        },
    ))
}

/// Opens the picker over the form's creature in a scene, its pictures
/// drawn at once, as a picture keeps only its first frames.
pub(crate) fn scene(s: &mut App) {
    let which = s.windows.first_id();
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    let Some(mut choosing) = opened.form.avatar().and_then(Choosing::open) else {
        return;
    };
    choosing.draw_now(2.);
    opened.picker_opening += 1;
    opened.choosing = Some(Box::new(choosing));
}

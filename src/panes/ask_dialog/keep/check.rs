//! Park for later and Unpark when the press may not be the person's own.
//! A press is held as the dialog showed it: the open ask, the computer and
//! link it answers on, the question as asked and listed, whether it is
//! parked and with what note, and the note step with its words. The press
//! goes through [`screen_reader::perform`], which passes the input gate
//! once and first asks the computer to confirm a screen reader's press or
//! a key with no physical key behind it; the keep or stop goes only while
//! the dialog still offers exactly what was pressed.

use std::rc::Rc;

use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::ask_dialog::answer;
use alfonso_core::wire::ask_keep::Keep;
use rune::Tx;

use super::super::Dialog;
use super::super::filed::Filed;
use super::{KEEP_SEND, STOP, can_keep, go, waiting};
use crate::source::Data;
use crate::source::screen_reader::{self, Target};
use crate::state::{App, WindowId};

/// What the computer check shows for each write. Neither names the
/// question nor quotes the note.
const KEEP_SUMMARY: &str = "Park the selected question for later";
const STOP_SUMMARY: &str = "Unpark the selected question";

/// The two writes the dialog's foot and keys make about parking.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    /// Park for later in the note step, or Return in its note.
    Keep,
    /// Unpark, or k on a parked question.
    Stop,
}

/// A press on Park for later or Unpark, as the dialog showed it then.
struct Pressed {
    action: Action,
    /// The question, where it is answered, and how it was asked and listed.
    filed: Filed,
    /// The note step's revision ([`super::Step`]).
    step: u64,
    /// The note's words, for a keep.
    words: Option<String>,
    keep: Keep,
    revision: Option<u64>,
}

impl Pressed {
    /// What `action` would act on in the window `which` now, if the dialog
    /// offers it.
    fn of(s: &App, which: WindowId, action: Action) -> Option<Self> {
        let (_, kept) = can_keep(s, which)?;
        if kept != (action == Action::Stop) {
            return None;
        }
        let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
            return None;
        };
        let words = match action {
            Action::Keep => Some(opened.keep.note.as_ref()?.text.clone()),
            Action::Stop => None,
        };
        let keep = match &words {
            Some(words) => Keep::with_note(words),
            None => Keep::Stop,
        };
        Some(Self {
            action,
            filed: Filed::of(s, opened)?,
            step: opened.keep.revision,
            words,
            keep,
            revision: opened.write_at.as_ref().and_then(|at| {
                s.data
                    .asks
                    .parking_revision(at.place.computer(), &opened.id)
            }),
        })
    }

    /// The operation the window `owner` offers for the press now, if the
    /// dialog still shows the same ask, step and words, and the question is
    /// still the one pressed for, listed as it was.
    fn current(&self, s: &App, owner: WindowId) -> Option<Operation> {
        let (id, kept) = can_keep(s, owner)?;
        if id != self.filed.id || kept != (self.action == Action::Stop) {
            return None;
        }
        let Some(Dialog::Ask(opened)) = &*s.windows.get(owner).dialog else {
            return None;
        };
        let words = opened.keep.note.as_ref().map(|note| note.text.as_str());
        if opened.keep.revision != self.step
            || (self.action == Action::Keep && words != self.words.as_deref())
            || !self.filed.holds(s, opened)
        {
            return None;
        }
        Some(super::super::send::bound(
            s,
            owner,
            answer::keeping_at(&id, &self.keep, self.revision),
        ))
    }
}

/// Keeps or stops keeping the question open in the window, on `press`,
/// which the control's own key counted once. The person's own pointer or
/// physical key writes at once; any other press asks the computer check
/// first and writes once that is confirmed. Opening the check sends,
/// changes and marks nothing.
pub(super) fn submit(s: &mut App, action: Action, press: Press, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    // Words typed since the field's edit handler last looked count as an
    // edit before the press, never as one after it.
    let behind = matches!(
        &*s.windows.get(which).dialog,
        Some(Dialog::Ask(opened)) if opened.keep.edited()
    );
    if behind && let Some(opened) = waiting(s, which) {
        opened.keep.notice();
    }
    let Some(pressed) = Pressed::of(s, which, action) else {
        return;
    };
    let (control, summary) = match action {
        Action::Keep => (KEEP_SEND, KEEP_SUMMARY),
        Action::Stop => (STOP, STOP_SUMMARY),
    };
    let pressed = Rc::new(pressed);
    let current = pressed.clone();
    let arrival = pressed.clone();
    screen_reader::perform(
        s,
        tx,
        control,
        summary.into(),
        press,
        Target::new(
            move |s: &App, owner| current.current(s, owner),
            move |data: &Data, _| arrival.filed.arrived(data),
        ),
        move |s, tx| {
            go(
                s,
                tx.window_key(),
                pressed.filed.id.clone(),
                pressed.keep.clone(),
                pressed.revision,
            )
        },
    );
}

//! The local approval key's set-up step in place of an action that needs it.
//! The press starts only setup; no answer or reviewed write comes with it.

use std::cell::{Cell, RefCell};

use alfonso_core::approval_registration::{LocalState, PreparedLocal, Ticket};
use alfonso_core::panes::approval_key::{self as words, CardStage};
use alfonso_core::panes::computers::LOCAL_ROW;
use rune::Tx;

use super::{owner, presses};
use crate::state::{App, WindowId};

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Step(PreparedLocal, Option<Ticket>);

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) label: String,
    pub(crate) note: String,
    pub(crate) step: Option<Step>,
    picture: bool,
}

impl Offer {
    pub(crate) fn ready(&self) -> bool {
        self.step.is_some() || self.picture && self.label == words::SET_UP_APPROVALS
    }
}

#[derive(Default)]
pub(crate) struct Drawn {
    offer: RefCell<Option<Offer>>,
    revision: Cell<u64>,
}

impl Drawn {
    /// Rune releases the pointer on the current handler at the pressed path.
    /// Retire that path when the setup step changes under the pointer.
    pub(crate) fn keep(&self, offer: Option<&Offer>) -> u64 {
        if self.offer.borrow().as_ref() != offer {
            *self.offer.borrow_mut() = offer.cloned();
            self.revision.set(self.revision.get() + 1);
        }
        self.revision.get()
    }

    pub(crate) fn offer(&self) -> Option<Offer> {
        self.offer.borrow().clone()
    }
}

/// Called only where the reviewed operation lacks this computer's own key.
pub(crate) fn offer(s: &App, seat: &owner::Seat) -> Option<Offer> {
    let keys = &s.data.approval_keys;
    let here = keys.here_view();
    let stage = match here.state {
        LocalState::Off => CardStage::NotSetUp,
        LocalState::SettingUp => CardStage::SettingUp,
        LocalState::Confirming => match owner::local_step(s) {
            Some((_, Some(attempt))) if keys.owns_local(seat, &attempt) => CardStage::Typed,
            _ => CardStage::SettingUp,
        },
        _ => return None,
    };
    let face = words::card_here(&here.here(keys.system), stage);
    let step = matches!(stage, CardStage::NotSetUp | CardStage::Typed)
        .then(|| owner::local_step(s).map(|(step, attempt)| Step(step, attempt)))
        .flatten();
    let note = match (stage, face.notice) {
        (CardStage::NotSetUp, Some((note, words::Line::Refusal))) => note,
        (CardStage::SettingUp, _) => words::SETTING_UP.to_owned(),
        (CardStage::Typed, Some((summary, _))) => summary,
        _ => alfonso_core::panes::lasting::Blocked::NotSetUp {
            once_sets_up: false,
        }
        .words()
        .to_owned(),
    };
    Some(Offer {
        label: face.button?,
        note,
        step,
        picture: scene_blocked(s),
    })
}

pub(crate) fn scene_blocked(s: &App) -> bool {
    s.sample()
        && s.data
            .approval_keys
            .here_scene
            .as_ref()
            .is_some_and(|here| matches!(here.state, LocalState::Off | LocalState::SettingUp))
}

/// A picture of the setup step is look-only and holds no key or planned call.
pub(crate) fn scene(s: &mut App, state: LocalState) {
    s.data.approval_keys.scene_here(super::HereView {
        state,
        key: words::KeyState::Missing,
        note: None,
        typed: None,
        registered: false,
        vault: false,
    });
}

pub(crate) fn seat(window: WindowId, surface: owner::Surface, control: &str) -> owner::Seat {
    owner::Seat {
        window,
        surface,
        control: control.to_owned(),
    }
}

/// A pointer release or Return can start setup only for the step drawn in
/// that window.
pub(crate) fn pressed(s: &mut App, seat: owner::Seat, drawn: &Step, tx: &mut Tx) {
    if tx.key_repeat()
        || s.sample()
        || s.windows.id_of(tx.window_key()) != seat.window
        || !owner::shown(s, &seat, LOCAL_ROW)
        || !owner::local_step(s)
            .is_some_and(|(step, attempt)| step == drawn.0 && attempt == drawn.1)
    {
        return;
    }
    let press = s.press_kind(&seat.control, tx);
    presses::local(s, seat, drawn.0.clone(), drawn.1.as_ref(), press);
    tx.instant();
}

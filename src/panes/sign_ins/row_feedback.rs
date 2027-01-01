//! The row or form already visible when its next sign-in request goes out.

use alfonso_core::sign_ins::state::{Effect, PanelPhase, WriteId, WriteKind};
use alfonso_core::sign_ins::{rows::RowAction, uses::Listing};
use rune::{Tx, WakeKey};

use super::{State, session};
use crate::state::App;
use crate::ui::action::Waiting;

const START_WAKE: WakeKey = WakeKey::new(0x5349_474e_5354_4152);
const SUBMIT_WAKE: WakeKey = WakeKey::new(0x5349_474e_5355_424d);
const REMOVE_WAKE: WakeKey = WakeKey::new(0x5349_474e_524d_4f56);

#[derive(Default)]
pub(super) struct Feedback {
    pub(super) start: Option<Start>,
    pub(super) submit: Option<Submission>,
    pub(super) remove: Option<Removal>,
}

pub(super) struct Start {
    pub(super) at: Listing,
    pub(super) id: WriteId,
    pub(super) prior_opening: Option<Listing>,
    pub(super) from: From,
    pub(super) wait: Waiting,
}

pub(super) enum From {
    Row(RowAction),
    Retry(Box<session::RetryFace>),
}

pub(super) struct Submission {
    pub(super) id: WriteId,
    pub(super) previous_problem: Option<String>,
    pub(super) wait: Waiting,
}

pub(super) struct Removal {
    pub(super) at: Listing,
    pub(super) id: WriteId,
    pub(super) wait: Waiting,
    pub(super) previous_note: Option<String>,
}

pub(super) fn removed(
    state: &mut State,
    effect: &Option<Effect>,
    previous_note: Option<String>,
    now: std::time::Instant,
) {
    if let Some(Effect::Write {
        id,
        kind: WriteKind::Remove,
        ..
    }) = effect
        && let Some(at) = super::actions::opened(state)
    {
        state.row_feedback.remove = Some(Removal {
            id: *id,
            at,
            wait: Waiting::start(now),
            previous_note,
        });
    }
}

impl Feedback {
    pub(super) fn keeps_focus(&self, id: WriteId, phase: &PanelPhase, input: bool) -> bool {
        (matches!(phase, PanelPhase::Starting)
            && self.start.as_ref().is_some_and(|start| start.id == id))
            || (matches!(phase, PanelPhase::Live(_))
                && !input
                && self.submit.as_ref().is_some_and(|submit| submit.id == id))
    }

    pub(super) fn row_start(&self, at: &Listing) -> Option<&Start> {
        self.start
            .as_ref()
            .filter(|start| start.at == *at && matches!(start.from, From::Row(_)))
    }
}

pub(super) fn started(
    state: &mut State,
    at: Listing,
    id: WriteId,
    prior_opening: Option<Listing>,
    from: From,
    now: std::time::Instant,
) {
    state.row_feedback.start = Some(Start {
        at,
        id,
        prior_opening,
        from,
        wait: Waiting::start(now),
    });
}

pub(super) fn submitted(
    state: &mut State,
    id: WriteId,
    previous_problem: Option<String>,
    now: std::time::Instant,
) {
    state.row_feedback.submit = Some(Submission {
        id,
        previous_problem,
        wait: Waiting::start(now),
    });
}

pub(super) fn poll(s: &mut App, showing: bool, tx: &mut Tx) -> bool {
    let state = &s.panes.sign_ins;
    let showing = showing && !state.secrets.selected;
    let now = crate::gate::now(s);
    let panel = state.vault.panel();
    let start = state.row_feedback.start.as_ref();
    let pending = start.is_some_and(|start| {
        showing
            && panel.is_some_and(|panel| {
                panel.id() == start.id && *panel.phase() == PanelPhase::Starting
            })
    });
    let next = if pending {
        start.unwrap().wait.advance(now)
    } else {
        Waiting::Ready
    };
    let start_changed = start.is_some_and(|start| start.wait != next);
    next.wake(now, START_WAKE, tx);
    let submit = state.row_feedback.submit.as_ref();
    let submitted = submit
        .filter(|submit| {
            showing
                && panel.is_some_and(|panel| {
                    panel.id() == submit.id
                        && matches!(panel.phase(), PanelPhase::Live(_))
                        && panel.submission().is_none()
                        && panel.problem().is_none()
                })
        })
        .map(|submit| submit.wait.advance(now))
        .unwrap_or_default();
    submitted.wake(now, SUBMIT_WAKE, tx);
    let removing = state.row_feedback.remove.as_ref();
    let removal = removing
        .filter(|remove| {
            showing
                && state.vault.generation() == remove.id.generation
                && super::actions::opened(state).as_ref() == Some(&remove.at)
        })
        .map(|remove| remove.wait.advance(now))
        .unwrap_or_default();
    removal.wake(now, REMOVE_WAKE, tx);
    if start_changed
        || submit.is_some_and(|submit| submit.wait != submitted)
        || removing.is_some_and(|remove| remove.wait != removal)
    {
        let feedback = &mut s.panes.sign_ins.row_feedback;
        if next.busy() {
            feedback.start.as_mut().unwrap().wait = next;
        } else {
            feedback.start = None;
        }
        if submitted.busy() {
            feedback.submit.as_mut().unwrap().wait = submitted;
        } else {
            feedback.submit = None;
        }
        if removal.busy() {
            feedback.remove.as_mut().unwrap().wait = removal;
        } else {
            feedback.remove = None;
        }
        return true;
    }
    false
}

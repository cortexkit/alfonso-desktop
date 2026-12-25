//! Apply's one press for a Budgets review that starts a new one-off media
//! amount, from the app's side: the press authorizes the reviewed approval
//! at its window's gate without using it, and asks for the fresh plan
//! through this driver; when that plan has answered, the window that
//! pressed checks that the press still stands, has core check the plan
//! (`review::LevelReview::chain_check`), uses the authorization and sends
//! the one apply. The rules of the chain are core's
//! (`alfonso_core::panes::settings::review`, its `chain` module).
//!
//! The press stops, sending no apply, as soon as anything it stood on goes:
//! its window moves, stops being active, closes, comes to only look, or
//! stops showing the draft; the Review dialog it was made in is covered,
//! replaced or closed; the daemon connection changes; or the gate no longer
//! holds its authorization when the plan has answered.

use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::settings::{review, words};
use alfonso_core::wire::settings::digest;

use super::{Driver, Request, Transport};
use crate::panes::analytics::budget_edit;
use crate::shown::Shown;
use crate::state::{App, Which};

/// Where an Apply press that started a chain was made.
#[derive(Clone)]
pub(super) struct Pressed {
    /// The review it was made on, which names the window that owns it.
    plan: review::PlanId,
    /// The Budgets pane the Review dialog it was made in belongs to.
    pane: u64,
    /// The daemon connection it was made over.
    transport: Transport,
}

impl Driver {
    /// Apply in Budgets' Review dialog of `plan`, whose draft starts a new
    /// one-off amount: the press's time is the amount's start, the gate
    /// authorizes `operation` without using it, and the fresh plan is
    /// asked for. The approval itself goes only from [`Self::poll_chain`].
    pub(super) fn press_chain(
        s: &mut App,
        plan: &review::PlanId,
        control: &str,
        operation: Operation,
        tx: &rune::Tx,
    ) {
        let window = s.windows.id_of(tx.window_key());
        let Some(pane) = budget_edit::review_pane(s, window, plan) else {
            return;
        };
        // The moment the person pressed Apply, from which every new one-off
        // amount counts.
        let since_ms = s.clock.now();
        if !s.authorizes(control, &operation, tx) {
            return;
        }
        let transport = s.data.settings_reads.transport;
        let state = Shown::peek(&s.data.settings);
        let mut request = None;
        Shown::apply(&mut s.data.settings_reads, |inbox| {
            let level = &mut inbox.levels;
            request = level
                .review
                .chain(state, &level.reads, plan, &operation, since_ms);
            level.pressed = request.as_ref().map(|_| Pressed {
                plan: plan.clone(),
                pane,
                transport,
            });
            true
        });
        if let Some(review::PlanRequest { id, bases, edits }) = request {
            Shown::quiet(&mut s.settings_reads)
                .send(s.live.as_ref(), Request::LevelPlan { id, bases, edits });
        }
    }

    /// At each poll of window `tx`: stops an Apply press that no longer
    /// stands, and once its fresh plan has answered, in the window that
    /// pressed, checks it, uses the press's authorization and sends the
    /// one apply. Says whether anything changed.
    pub(crate) fn poll_chain(s: &mut App, tx: &rune::Tx) -> bool {
        let level = &s.data.settings_reads.levels;
        let Some((plan, authorized)) = level
            .review
            .chained()
            .map(|(plan, operation)| (plan.clone(), operation.clone()))
        else {
            // The press ended in core (a refusal, a cancel, a drop):
            // nothing is left of it here.
            if level.pressed.is_some() {
                Shown::quiet(&mut s.data.settings_reads).levels.pressed = None;
            }
            return false;
        };
        let pressed = level.pressed.clone().filter(|pressed| pressed.plan == plan);
        let window = s.windows.numbered_id(plan.owner.0);
        let (Some(pressed), Some(window)) = (pressed, window) else {
            Self::halt_chain(s, words::PLAN_UNVERIFIED);
            return true;
        };
        // Only the window that pressed checks and sends.
        if window != s.windows.id_of(tx.window_key()) {
            return false;
        }
        let stands = !s.windows.get(window).gate.looks_only()
            && Self::owner(s, window) == plan.owner
            && budget_edit::review_pane(s, window, &plan) == Some(pressed.pane)
            && crate::panes::settings::shows_draft(s, window, &plan.key)
            && s.data.settings_reads.transport == pressed.transport
            && s.settings_reads.linked(s.live.as_ref(), &s.data);
        if !stands {
            Self::halt_chain(s, words::PLAN_UNVERIFIED);
            return true;
        }
        let level = &s.data.settings_reads.levels;
        if !level.review.chain_answered() {
            return false;
        }
        // Still active and settled now, as the press was.
        let now = crate::gate::now(s);
        if s.windows
            .get(window)
            .gate
            .check_press(Press::Direct, now)
            .is_err()
        {
            Self::halt_chain(s, words::PLAN_UNVERIFIED);
            return true;
        }
        let checked = level.review.chain_check(&s.data.settings, &level.reads);
        let operation = match checked {
            Ok(operation) if digest(&operation.target).is_ok() => operation,
            Ok(_) => {
                Self::halt_chain(s, words::PLAN_MISMATCH);
                return true;
            }
            Err(why) => {
                Self::halt_chain(s, why);
                return true;
            }
        };
        if !s.consumes(window, &authorized) {
            Self::halt_chain(s, words::PLAN_UNVERIFIED);
            return true;
        }
        let mut sent = None;
        let state = Shown::peek(&s.data.settings);
        Shown::apply(&mut s.data.settings_reads, |inbox| {
            let level = &mut inbox.levels;
            sent = level.review.chain_sent(state, &level.reads, &operation);
            level.pressed = None;
            level.applying = sent.clone();
            true
        });
        if let Some(id) = sent {
            Shown::quiet(&mut s.settings_reads)
                .send(s.live.as_ref(), Request::LevelApply { id, operation });
        }
        true
    }

    /// Window `which` moved, changed size or stopped being active: an
    /// Apply press made there stops, as the gate drops its authorization.
    pub(crate) fn window_unsettled(s: &mut App, which: impl Which) {
        let owner = Self::owner(s, which);
        let pressed_here = Self::level_review(&s.data)
            .chained()
            .is_some_and(|(plan, _)| plan.owner == owner);
        if pressed_here {
            Self::halt_chain(s, words::PLAN_UNVERIFIED);
        }
    }

    /// Stops the Apply press under way before its apply goes: no apply is
    /// sent, the draft stays, and the review closes saying `why`.
    fn halt_chain(s: &mut App, why: &'static str) {
        Shown::apply(&mut s.data.settings_reads, |inbox| {
            inbox.levels.pressed = None;
            inbox.levels.review.halt_chain(why)
        });
        s.wake_for_poll();
    }
}

//! What a full review's dialog needs from outside the window: each new
//! review opens in the window the person is in, a paired Approve's system
//! check runs on a thread that may wait, and a paired answer goes out on the
//! runtime. Every result comes back through the app's inbox and is taken at
//! the next poll, on the window's thread, which alone decides what it does.
//!
//! This computer's own reviews need only the first of these: their service
//! (`operator_local`) hands the answer to the daemon, which runs the check.

use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::{Duration, Instant};

use alfonso_core::operator_review::{ReviewDeadline, ReviewIdentity, ReviewScope};
use alfonso_core::panes::approvals_panel::PresenceRow;
use alfonso_core::visible_text::confirmation;
use alfonso_core::wire::conn::CancelWrite;

use super::super::super::ApprovalKeys;
use super::super::review_answers::{ReviewDispatch, ReviewReply, ReviewVerification};
use super::super::window_in_use;
use super::{Checked, HELD, Handoff, PairedCheck};
use crate::dialog::one_holder::By;
use crate::source::{Data, Live};
use crate::state::App;

/// How long the thread that is about to open the system's check waits for
/// the window to say that it still may. A window that takes longer shows
/// something else to the person by then, so no check opens.
const ASK_FOR: Duration = Duration::from_secs(5);

/// What the driver's own work brought since the last poll.
#[derive(Default)]
pub(super) struct Arrived {
    asks: Vec<Ask>,
    checked: Vec<Checked>,
    replies: Vec<ReviewReply>,
}

/// A thread asks whether the check its press is for may still open.
struct Ask {
    handoff: Arc<Handoff>,
    verification: ReviewVerification,
    answer: SyncSender<bool>,
}

/// Takes what came back, opens new reviews, and starts the work the last
/// presses left. A run with no live sources, as in most tests, starts none.
pub(super) fn run(s: &mut App) {
    let arrived = std::mem::take(&mut s.data.approval_keys.full_reviews.arrived);
    for ask in arrived.asks {
        let may = super::may_verify(s, &ask.handoff, &ask.verification);
        // The thread may have stopped waiting, and then opens nothing.
        let _ = ask.answer.send(may);
    }
    for checked in arrived.checked {
        super::checked(s, checked);
    }
    for reply in arrived.replies {
        super::settled(s, reply);
    }
    offer(s);
    if s.live.is_none() {
        return;
    }
    let checks = super::take_checks(s);
    let sends = super::take_sends(s);
    let now = crate::gate::now(s);
    if let Some(live) = &*s.live {
        for check in checks {
            live.check_review(check);
        }
        for dispatch in sends {
            live.send_review(&mut s.data, dispatch, now);
        }
    }
}

/// Opens each review that can be answered here and hasn't been offered yet,
/// in the window the person is in, the one that ends first underneath.
fn offer(s: &mut App) {
    #[cfg(test)]
    let offers = s.data.approval_keys.full_reviews.offers;
    #[cfg(not(test))]
    let offers = false;
    if s.live.is_none() && !offers {
        return;
    }
    let mut due = answerable(&s.data.approval_keys, crate::gate::now(s));
    due.retain(|(_, identity)| {
        !s.data
            .approval_keys
            .full_reviews
            .offered
            .contains_key(identity)
    });
    due.sort_by_key(|(deadline, _)| std::cmp::Reverse(*deadline));
    for (deadline, identity) in due {
        let which = window_in_use(s);
        super::show(s, By::Itself(which), &identity);
        s.data
            .approval_keys
            .full_reviews
            .offered
            .insert(identity, deadline);
    }
}

/// Every review a press here could answer now.
fn answerable(keys: &ApprovalKeys, now: Instant) -> Vec<(ReviewDeadline, ReviewIdentity)> {
    let local = keys
        .local_reviews
        .iter()
        .flat_map(|(_, rows)| rows)
        .filter(|(.., authority)| authority.is_some())
        .map(|(facts, deadline, ..)| (*deadline, facts.identity().clone()));
    let paired = keys
        .presence
        .review_rows(&keys.registration, now)
        .filter(|row| row.authority.is_some())
        .map(|row| (row.deadline, row.facts.identity().clone()));
    local
        .chain(paired)
        .filter(|(deadline, _)| !deadline.is_expired(now))
        .collect()
}

/// The reviews only this computer can answer that were closed without an
/// answer and are in no window's dialog now, for Approvals in the title bar.
/// `shown` holds what the windows' dialogs show.
pub(in crate::source::approval_key::presence_ui) fn waiting(
    s: &App,
    shown: &[(String, String)],
) -> Vec<PresenceRow> {
    let keys = &s.data.approval_keys;
    let now = crate::gate::now(s);
    answerable(keys, now)
        .into_iter()
        .filter_map(|(_, identity)| {
            let desk = &keys.full_reviews;
            if !desk.offered.contains_key(&identity) {
                return None;
            }
            let number = desk.reviews.get(&identity)?.number.to_string();
            if shown
                .iter()
                .any(|(origin, id)| origin == HELD && *id == number)
            {
                return None;
            }
            let listed = super::listed(keys, &identity, now)?;
            let review = listed.facts.presentation();
            (review.scope() != ReviewScope::Shared).then(|| PresenceRow {
                computer: HELD.into(),
                request_id: number,
                who: format!(
                    "{} on {}",
                    confirmation(review.asked_by()),
                    confirmation(review.computer_name())
                ),
                summary: confirmation(review.title()),
                expires_at_ms: review.expires_at_ms() as i64,
                clock: Default::default(),
            })
        })
        .collect()
}

/// Opens the review held as `held` again, by the person's press on its row
/// in Approvals. False when `held` names no review.
pub(crate) fn reopen(s: &mut App, by: By<'_>, held: &(String, String)) -> bool {
    let Some(identity) = s.data.approval_keys.full_reviews.identity_of(held) else {
        return false;
    };
    super::show(s, by, &identity);
    true
}

impl Live {
    /// Runs a paired Approve's system check on a thread that may wait for
    /// the person, after asking the window whether it may still open.
    fn check_review(&self, check: PairedCheck) {
        let out = self.out.clone();
        self.runtime.spawn_blocking(move || {
            let window = out.clone();
            let checked = check.verify(|handoff, verification| {
                let (answer, heard) = sync_channel(1);
                let ask = Ask {
                    handoff: handoff.clone(),
                    verification,
                    answer,
                };
                window.change(move |data| {
                    data.approval_keys.full_reviews.arrived.asks.push(ask);
                }) && heard.recv_timeout(ASK_FOR).unwrap_or(false)
            });
            out.change(move |data| {
                data.approval_keys
                    .full_reviews
                    .arrived
                    .checked
                    .push(checked);
            });
        });
    }

    /// Sends a paired answer once, over the link its review came on.
    fn send_review(&self, data: &mut Data, dispatch: ReviewDispatch, now: Instant) {
        let (computer, link) = dispatch.route();
        let computer = computer.to_owned();
        let cancel = Arc::<CancelWrite>::default();
        let write = self.write_to_computer(data, &computer, link, &cancel);
        let call = dispatch.bind(&mut data.approval_keys, write, now);
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let reply = call.send(Instant::now).await;
            out.change(move |data| {
                data.approval_keys.full_reviews.arrived.replies.push(reply);
            });
        });
    }
}

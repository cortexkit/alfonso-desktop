//! A fleet card's Allow on this computer's list after the press that
//! counted: the vault commit it hands on, what the vault and then
//! Approvals send back, and the one choice a grant takes.
//!
//! Every step goes through the app-wide record of the filing
//! (`fleet_attempts`, core's `fleet_secret_card::local::Attempts`), so what
//! one window starts no other window repeats, and what comes back is kept
//! for the whole app even after the window that pressed has closed. Each
//! reply is read whole before anything else reads it. A grant is final:
//! its one choice goes only while the press's own window still shows the
//! very review the grant was made from, on the app's clock at that moment.
//! Otherwise no choice goes, and the vault withdraws the card it holds
//! open. Nothing is ever sent again by itself.

use alfonso_core::fleet_secret_card::local::replies::{self, Chosen, Committed};
use alfonso_core::fleet_secret_card::local::{AttemptKey, Handoff};
use alfonso_core::fleet_secret_card::readback::Target;
use alfonso_core::panes::ask_dialog::approval;
use alfonso_core::wire::asks::Refused;
use alfonso_core::wire::consent::AnswerRequest;
use alfonso_core::wire::vault_answer::{self, Stopped};
use subc_client_rs::CallError;

use super::super::{Dialog, vault_home};
use super::fleet_readback::Route;
use crate::source::FleetReply;
#[cfg(test)]
use crate::source::VaultReply;
use crate::state::{App, WindowId};

/// Hands the commit the filing `key` holds to this computer's vault, once.
/// With no connection to hand it to, nothing left, so the filing is free
/// again, but only for a new press.
pub(super) fn send_commit(s: &mut App, here: WindowId, key: &AttemptKey) {
    let Some(request) = s
        .panes
        .ask_dialog
        .fleet_attempts
        .commit_of(key)
        .map(|handoff| handoff.request().clone())
    else {
        return;
    };
    #[cfg(test)]
    if let Some(wire) = s.panes.ask_dialog.vault_wire.clone() {
        let (_, _, body) = alfonso_core::wire::request(request.op, &request.params);
        let reply = wire(request.op, body);
        let key = key.clone();
        s.panes.ask_dialog.vault_calls.push(Box::pin(async move {
            let reply = reply.await.unwrap_or_else(|_| lost());
            VaultReply::Fleet(FleetReply::Commit { key, reply })
        }));
        return;
    }
    let sent = s
        .live
        .as_ref()
        .is_some_and(|live| live.send_fleet_commit(key.clone(), &request));
    if !sent {
        s.panes.ask_dialog.fleet_attempts.release(key, None);
        tell(s, here, key, vault_answer::NEVER_REACHED.into());
    }
}

/// Takes what came back for a fleet card's Allow or Decline, whichever
/// window polls.
pub(in crate::panes::ask_dialog) fn returned(s: &mut App, here: WindowId, reply: FleetReply) {
    match reply {
        FleetReply::Commit { key, reply } => committed(s, here, &key, &reply),
        FleetReply::Choice { key, reply } => chosen(s, here, &key, &reply),
        FleetReply::Decline { handoff, reply } => {
            super::fleet_decline::returned(s, here, *handoff, &reply)
        }
        FleetReply::Page { serial, reply } => {
            super::fleet_readback::landed(s, here, serial, &reply)
        }
    }
}

/// The vault's reply to the commit `key` had on its way. Its outcome is
/// recorded for the whole app first; a grant then takes its one choice,
/// and anything else is said on the card, in the words the vault answer
/// already uses, with only what the outcome leaves possible shown.
fn committed(s: &mut App, here: WindowId, key: &AttemptKey, reply: &Result<Vec<u8>, CallError>) {
    let received_at_ms = s.app_clock_ms();
    let original = s
        .panes
        .ask_dialog
        .fleet_attempts
        .commit_of(key)
        .map(read_back);
    let Some((owner, outcome)) =
        s.panes
            .ask_dialog
            .fleet_attempts
            .commit_returned(key, reply, received_at_ms)
    else {
        return;
    };
    let words = match outcome {
        Committed::Granted => return choose(s, here, owner, key),
        Committed::Refused => vault_answer::NONE_ALLOWED.into(),
        Committed::Cancelled { refusal, .. } => Stopped::ConfirmationRefused(refusal).message(),
        Committed::NotSent => vault_answer::NEVER_REACHED.into(),
        Committed::Uncertain => {
            // Only the filing's own list may yet tell whether it still
            // waits; nothing is sent again, whatever it tells.
            if let Some((target, route)) = original {
                super::fleet_readback::start(s, target, route, false);
            }
            Stopped::Unconfirmed.message()
        }
    };
    tell(s, here, key, words);
}

/// The filing a local Allow's `handoff` was issued for, and the connection
/// it went over, for the read of its list that alone may tell what became
/// of it.
fn read_back(handoff: &Handoff) -> (Target, Route) {
    let review = handoff.review();
    (
        Target::new(review.card(), review.filing()),
        Route::Local {
            epoch: review.serving().epoch,
        },
    )
}

/// The one choice after the grant `key` holds, only if the press's own
/// window still shows the opening it was made in, with the very review
/// the grant was made from, open on the app's clock read now. Otherwise no
/// choice goes, and the card says the vault holds the approval.
fn choose(s: &mut App, here: WindowId, owner: WindowId, key: &AttemptKey) {
    let now = s.app_clock_ms();
    let current = if s.windows.has(owner) {
        match &*s.windows.get(owner).dialog {
            Some(Dialog::Ask(opened)) if opened.id == key.card() => {
                vault_home::fleet_review(s, opened, now).ok()
            }
            _ => None,
        }
    } else {
        None
    };
    let request =
        current.and_then(|current| s.panes.ask_dialog.fleet_attempts.choose(key, &current, now));
    match request {
        Some(request) => send_choice(s, here, key, request),
        None => tell(s, here, key, held_unanswered("")),
    }
}

/// Hands the one choice to Approvals on this computer, once. With no
/// connection to hand it to, nothing left: the grant still has no choice
/// handed off.
fn send_choice(s: &mut App, here: WindowId, key: &AttemptKey, request: AnswerRequest) {
    #[cfg(test)]
    if let Some(wire) = s.panes.ask_dialog.vault_wire.clone() {
        let reply = wire(
            alfonso_core::wire::Op::ConsentAnswer,
            request.body().to_vec(),
        );
        let key = key.clone();
        s.panes.ask_dialog.vault_calls.push(Box::pin(async move {
            let reply = reply.await.unwrap_or_else(|_| lost());
            VaultReply::Fleet(FleetReply::Choice { key, reply })
        }));
        return;
    }
    let sent = match s.live.as_ref() {
        Some(live) => live.send_fleet_choice(&mut s.data, key.clone(), request),
        None => false,
    };
    if !sent {
        s.panes.ask_dialog.fleet_attempts.chose(key, false);
        tell(
            s,
            here,
            key,
            held_unanswered(&crate::source::no_notice_link()),
        );
    }
}

/// Approvals' reply to the one choice `key` had on its way. Only the
/// transport proving it never left leaves the grant with no choice handed
/// off; a refusal alone in its reply is said on the card beside the grant
/// it doesn't undo; anything else, an answer that looks taken included,
/// proves nothing yet: the card says nothing new and offers nothing more,
/// until its list drops it.
fn chosen(s: &mut App, here: WindowId, key: &AttemptKey, reply: &Result<Vec<u8>, CallError>) {
    let outcome = replies::chosen(reply);
    let handed_off = outcome != Chosen::NotSent;
    let original = s
        .panes
        .ask_dialog
        .fleet_attempts
        .handed_on()
        .find(|(_, handoff)| handoff.review().key() == *key)
        .map(|(_, handoff)| read_back(handoff));
    if s.panes
        .ask_dialog
        .fleet_attempts
        .chose(key, handed_off)
        .is_none()
    {
        return;
    }
    match (outcome, reply) {
        (Chosen::NotSent, Err(error)) => tell(
            s,
            here,
            key,
            held_unanswered(&alfonso_core::wire::out_of_reach("cingulate", error)),
        ),
        (Chosen::Refused(words), _) => tell(s, here, key, held_unanswered(&words)),
        _ => {
            if let Some((target, route)) = original {
                super::fleet_readback::start(s, target, route, false);
            }
            unproven(s, here, key)
        }
    }
}

/// Ends the sending row of the card `key` names, saying nothing on it:
/// Approvals may have taken the answer, which only the card leaving its
/// list shows for now, and nothing more is sent for the filing.
fn unproven(s: &mut App, here: WindowId, key: &AttemptKey) {
    let which = super::holder_or(s, key.card(), here);
    let round = key.round().unwrap_or_default();
    if let Some(opened) = super::waiting(s, which)
        .filter(|opened| opened.id == key.card() && opened.approval_round == Some(round))
    {
        opened.approval_sending = None;
        opened.exchange.sending = false;
    }
}

/// What the card says once the vault holds the grant but no answer from
/// this press is known to have reached the card: the grant stands, and
/// `why` says what happened to the answer.
fn held_unanswered(why: &str) -> String {
    Stopped::Unanswered(why.to_owned())
        .message()
        .trim_end()
        .to_owned()
}

/// Says `words` on the card `key` names, in the window that shows it,
/// ending its sending row. Nothing closes, in that window or any other.
fn tell(s: &mut App, here: WindowId, key: &AttemptKey, words: String) {
    let which = super::holder_or(s, key.card(), here);
    super::apply_approval_outcome(
        s,
        which,
        key.card(),
        key.round().unwrap_or_default(),
        approval::Outcome {
            settled: false,
            dialog: Err(Refused::new(words)),
        },
        false,
        true,
    );
}

#[cfg(test)]
fn lost() -> Result<Vec<u8>, CallError> {
    Err(CallError::OutcomeUnknown("lost reply".into()))
}

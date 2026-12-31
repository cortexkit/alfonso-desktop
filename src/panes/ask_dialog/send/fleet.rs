//! A fleet card's Allow on this computer's list after the press that
//! counted: the vault commit it hands on, what the vault and then
//! Approvals send back, and the one choice a grant takes.
//!
//! Every step goes through the app-wide record of the filing
//! (`fleet_attempts`, core's `fleet_secret_card::local::Attempts`), so what
//! one window starts no other window repeats, and what comes back is kept
//! for the whole app even after the window that pressed has closed. Each
//! reply is read whole before anything else reads it. A grant is final:
//! its one choice goes by itself only while the press's own window still
//! shows the very review the grant was made from, on the app's clock at that
//! moment. Nothing is ever sent again by itself. While the vault holds the
//! grant without an answer, or may hold it, the card offers one button, which
//! goes on with that same Allow ([`go_on`]), also after a start of the app.

use alfonso_core::fleet_secret_card::local::replies::{self, Chosen, Committed};
use alfonso_core::fleet_secret_card::local::{Again, AttemptKey, Handoff, UNPROVEN};
use alfonso_core::fleet_secret_card::readback::Target;
use alfonso_core::gate::Press;
use alfonso_core::panes::ask_dialog::approval;
use alfonso_core::wire::asks::Refused;
use alfonso_core::wire::consent::{AnswerRequest, Answered};
use alfonso_core::wire::vault_answer::{self, Stopped};
use subc_client_rs::CallError;

use super::super::{Dialog, vault_home};
use super::fleet_readback::Route;
use crate::source::FleetReply;
#[cfg(test)]
use crate::source::VaultReply;
use crate::state::{App, Which, WindowId};

/// Hands the commit the filing `key` holds to this computer's vault, once.
/// With no connection to hand it to, nothing left, so the filing is free
/// again, but only for a new press.
pub(super) fn send_commit(s: &mut App, here: WindowId, key: &AttemptKey) {
    let Some(commit) = s.panes.ask_dialog.fleet_attempts.commit(key) else {
        return;
    };
    #[cfg(test)]
    if let Some(wire) = s.panes.ask_dialog.vault_wire.clone() {
        let request = commit.request();
        let (_, _, body) = alfonso_core::wire::request(request.op, &request.params);
        let reply = wire(request.op, body);
        let key = key.clone();
        s.panes.ask_dialog.vault_calls.push(Box::pin(async move {
            let reply = reply.await.unwrap_or_else(|_| lost());
            commit.returned(&reply);
            VaultReply::Fleet(FleetReply::Commit { key, reply })
        }));
        return;
    }
    let sent = s
        .live
        .as_ref()
        .is_some_and(|live| live.send_fleet_commit(key.clone(), commit));
    if !sent {
        let attempts = &mut s.panes.ask_dialog.fleet_attempts;
        attempts.release(key);
        // Still held: the vault may have had the same commit before.
        let words = if attempts.went_over(key).is_some() {
            Stopped::Unconfirmed.message()
        } else {
            vault_answer::NEVER_REACHED.into()
        };
        tell(s, here, key, words);
    }
}

/// A press of the one button a fleet card offers while the vault holds its
/// grant without an answer, or may hold it. It goes on with the very Allow
/// that stopped: the same commit again, or the one choice made from the card
/// as it is served now. It acts only on the filing that Allow was made for,
/// listed here over the current connection, in the round the dialog shows,
/// and it passes the window's gate as that card's Allow, like the press that
/// began it.
pub(super) fn go_on(s: &mut App, which: impl Which, control: &str, press: Press) {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let approvals = &s.data.approvals;
    let epoch = s.data.sign_ins_transport_epoch.filter(|epoch| *epoch != 0);
    let Some(card) = approvals
        .cards
        .get(&opened.id)
        .filter(|card| approvals.computer_of(&card.id).is_none())
        .filter(|card| opened.approval_round == Some(card.round))
        .cloned()
    else {
        return;
    };
    let (Some(epoch), Some((stopped, _))) =
        (epoch, s.panes.ask_dialog.fleet_attempts.stopped(&card))
    else {
        return;
    };
    if approvals.fleet_served(&card.id) != Some(epoch) || super::answered_by_record(s, &card) {
        return;
    }
    let operation = super::bound(
        s,
        which,
        approval::operation(&card.id, &stopped.review().choice_named()),
    );
    #[cfg(test)]
    {
        s.panes.ask_dialog.last_answer_operation = Some(operation.clone());
    }
    if !s.allows_press(which, control, &operation, press) {
        return;
    }
    if s.sample() {
        return super::leave_sample(s, which, &card.id);
    }
    let Some(again) = s.panes.ask_dialog.fleet_attempts.again(&card, epoch) else {
        return;
    };
    if let Some(opened) = super::waiting(s, which) {
        let allow = opened.taken.options.iter().position(|option| option.grant);
        opened.approval_sending = allow.map(|index| (index, card.round));
        opened.answer_starts();
    }
    let here = s.windows.id_of(which);
    super::follow_answer(s, here);
    match again {
        Again::Commit(key) => send_commit(s, here, &key),
        Again::Choice(key, request) => send_choice(s, here, &key, *request),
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
    let attempts = &mut s.panes.ask_dialog.fleet_attempts;
    let original = read_back(attempts.went_over(key));
    let Some(outcome) = attempts.commit_returned(key, reply, received_at_ms) else {
        return;
    };
    let words = match outcome {
        Committed::Granted => return choose(s, here, key),
        Committed::Refused => vault_answer::NONE_ALLOWED.into(),
        Committed::Cancelled { refusal, .. } => Stopped::ConfirmationRefused(refusal).message(),
        Committed::NotSent => vault_answer::NEVER_REACHED.into(),
        Committed::TooLate => vault_answer::ALLOW_AGAIN.into(),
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
/// its last step went over, for the read of its list that alone may tell what
/// became of it.
fn read_back(went: Option<(&Handoff, u64)>) -> Option<(Target, Route)> {
    let (handoff, epoch) = went?;
    let review = handoff.review();
    let target = Target::new(review.card(), review.filing());
    Some((target, Route::Local { epoch }))
}

/// The one choice after the grant `key` holds, only if the press's own
/// window still shows the opening it was made in, with the very review
/// the grant was made from, open on the app's clock read now. Otherwise no
/// choice goes until the person presses the card's button for it, and the
/// card says the vault holds the approval.
fn choose(s: &mut App, here: WindowId, key: &AttemptKey) {
    let now = s.app_clock_ms();
    let owner = s.panes.ask_dialog.fleet_attempts.owner(key).copied();
    let current = if let Some(owner) = owner.filter(|owner| s.windows.has(*owner)) {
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
    let granted = s.panes.ask_dialog.fleet_attempts.written();
    let sent = match s.live.as_ref() {
        Some(live) => live.send_fleet_choice(&mut s.data, key.clone(), request, granted),
        None => false,
    };
    if !sent {
        let why = crate::source::no_notice_link();
        let attempts = &mut s.panes.ask_dialog.fleet_attempts;
        attempts.chose(key, &Chosen::NotSent, &why);
        tell(s, here, key, held_unanswered(&why));
    }
}

/// Approvals' reply to the one choice `key` had on its way. Taken, it
/// closes the card like any other answer: the vault had granted before.
/// After anything else the grant stands without its answer, and the card
/// says why, with the one button that sends the answer again. Approvals takes
/// a repeated answer as already given.
///
/// Approvals tells its list's watch before it replies, so the card has
/// often left the list by now.
fn chosen(s: &mut App, here: WindowId, key: &AttemptKey, reply: &Result<Vec<u8>, CallError>) {
    let outcome = replies::chosen(reply);
    let why = match (&outcome, reply) {
        (Chosen::NotSent, Err(error)) => alfonso_core::wire::out_of_reach("cingulate", error),
        (Chosen::Refused(words), _) => words.clone(),
        _ => UNPROVEN.into(),
    };
    let attempts = &mut s.panes.ask_dialog.fleet_attempts;
    let original = read_back(attempts.went_over(key));
    if !attempts.chose(key, &outcome, &why) {
        return;
    }
    if matches!(outcome, Chosen::Taken) {
        super::speak_accepted(s, key.card(), key.round().unwrap_or_default());
    }
    // Another filing may stand under the card's id by now, and its card must
    // not close for this one's answer.
    let still_listed = original.as_ref().is_none_or(|(target, route)| {
        super::fleet_readback::still_the_filing(s, here, route, target)
    });
    match outcome {
        Chosen::Taken if still_listed => {
            let which = super::holder_or(s, key.card(), here);
            super::apply_approval_outcome(
                s,
                which,
                key.card(),
                key.round().unwrap_or_default(),
                approval::outcome(Ok(Answered::Taken)),
                false,
                true,
            );
        }
        Chosen::NotSent | Chosen::Refused(_) => tell(s, here, key, held_unanswered(&why)),
        Chosen::Taken | Chosen::Unproven => {
            if let Some((target, route)) = original {
                super::fleet_readback::start(s, target, route, false);
            }
            unproven(s, here, key)
        }
    }
}

/// Ends the sending row of the card `key` names with no word of its own:
/// Approvals may have taken the answer, which the card leaving its list
/// would show.
fn unproven(s: &mut App, here: WindowId, key: &AttemptKey) {
    let which = super::holder_or(s, key.card(), here);
    let round = key.round().unwrap_or_default();
    super::uncertain(s, key.card(), round);
    if let Some(opened) =
        super::sending(s, which, key.card()).filter(|opened| opened.approval_round == Some(round))
    {
        opened.approval_sending = None;
        opened.exchange.sending = false;
    }
}

/// What the card says once the vault holds the grant but no answer from
/// this press is known to have reached the card: the grant stands, and
/// `why` says what happened to the answer.
fn held_unanswered(why: &str) -> String {
    Stopped::Unanswered(why.to_owned()).message()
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

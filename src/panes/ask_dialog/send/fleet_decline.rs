//! A fleet card's one Decline, on this computer's list or a paired
//! computer's, from the press that counted to what Approvals sent back.
//!
//! A press acts only on the review its row was drawn from
//! (core's `fleet_secret_card::decline`), while that is still the current
//! one, strictly before the filing's own deadline on the app's clock read
//! at the press, and only while nothing else of the same filing is under
//! way, was handed a choice or ended in doubt anywhere in the app. It goes
//! through the window's gate as the card's `ask.answer` Decline, bound to
//! the paired computer on that route, and spends that operation even when
//! a check failed, in which case nothing is sent. The answer is built
//! afresh, with both fleet features, never taken from one kept for an
//! earlier card under the same id. A Decline builds no envelope, asks no
//! vault, signs and commits nothing, and needs neither this computer's
//! machine id nor an approval key.
//!
//! Whatever comes back, nothing is sent again by itself, and a Decline that
//! failed, was lost or never left is never offered again. Only a record of
//! the very filing declined settles its card; a card that replaced it under
//! the same id is never settled or closed by it.

use alfonso_core::fleet_secret_card::decline::{self, Declined, Feed, Handoff, Review};
use alfonso_core::fleet_secret_card::local::AttemptKey;
use alfonso_core::fleet_secret_card::readback::Target;
use alfonso_core::fleet_secret_card::{self, paired};
use alfonso_core::gate::Press;
use alfonso_core::panes::ask_dialog::answer::Armed;
use alfonso_core::panes::ask_dialog::approval;
use alfonso_core::wire::asks::Refused;
use alfonso_core::wire::consent::{Answered, Card};
use rune::Tx;
use subc_client_rs::CallError;

use super::super::{Dialog, Opened, sender, vault_home};
use super::fleet_readback::Route;
use crate::shared_clock;
#[cfg(test)]
use crate::source::{FleetReply, VaultReply};
use crate::state::{App, Which, WindowId};

/// The Decline the fleet card open in `opened` may take at `now_ms` on this
/// computer's clock, from
/// what the app holds now: the card as its list holds it, the round the
/// dialog opened on, the list that serves it with the connection or link
/// generation its watch last served it over, and, on a paired computer's
/// list, this desktop's pairing there. None when the card takes no Decline
/// then, when no watch delivery over the list's current generation serves
/// it (its watch was lost since, or it was listed twice), or when a
/// Decline of the same filing can't go for the whole app.
pub(in crate::panes::ask_dialog) fn review(
    s: &App,
    opened: &Opened,
    now_ms: i64,
) -> Option<Review> {
    let now_ms = opened.card_clock(s).their_time(now_ms);
    let card = s.data.approvals.cards.get(&opened.id)?;
    if opened.closed.is_some() || opened.approval_round != Some(card.round) {
        return None;
    }
    let served = s.data.approvals.fleet_served(&card.id)?;
    let feed = match s.data.approvals.computer_of(&card.id) {
        None => {
            let epoch = s.data.sign_ins_transport_epoch.filter(|epoch| *epoch != 0);
            if epoch != Some(served) {
                return None;
            }
            Feed::Local { epoch: served }
        }
        Some(computer) => {
            let binding = s
                .data
                .computer_bindings
                .get(computer)
                .map(|binding| binding.number);
            if binding != Some(served) {
                return None;
            }
            Feed::Paired {
                computer: computer.to_owned(),
                binding,
                pairing: s
                    .data
                    .approval_keys
                    .registration
                    .pairing_identity(computer)
                    .as_ref()
                    .map(decline::Pairing::of),
            }
        }
    };
    decline::review(card, feed, crate::shown::Shown::version(&s.data.approvals))
        .filter(|review| review.open_at(now_ms) && may_go(s, review, card))
}

/// Whether, for the whole app, `review`'s Decline may still go: no Allow of
/// the same filing on this computer's list is under way, was handed a
/// choice or ended in doubt, and no Decline of it went before, on either
/// route.
fn may_go(s: &App, review: &Review, card: &Card) -> bool {
    if super::answered_by_record(s, card) {
        return false;
    }
    match held(s, review, card) {
        Some(Held::Local(key)) => s.panes.ask_dialog.fleet_attempts.declines(&key),
        Some(Held::Paired(key)) => s.panes.ask_dialog.fleet_paired.declines(&key),
        None => false,
    }
}

/// The app-wide key a Decline is held under, on its route.
enum Held {
    Local(AttemptKey),
    Paired(paired::AttemptKey),
}

/// The key `review`'s Decline of `card` is held under: on this computer's
/// list, under the machine id the app trusts now, or under every one when
/// it trusts none; on a paired computer's list, under the pairing the
/// review was made with, or under every one when it wasn't known.
fn held(s: &App, review: &Review, card: &Card) -> Option<Held> {
    match review.paired_key() {
        Some(key) => Some(Held::Paired(key)),
        None => AttemptKey::decline(card, vault_home::trusted_machine(s)).map(Held::Local),
    }
}

/// A press on the Decline a fleet card drew, acting on `drawn`, the review
/// that row was drawn from. As any card's Decline, a first press readies
/// it and the next one answers.
pub(super) fn pressed(
    s: &mut App,
    index: usize,
    drawn: Review,
    press: Press,
    decline: Option<&super::DeclineOnce>,
    tx: &mut Tx,
) {
    let can = super::can_act(s, tx.window_key());
    let clock = shared_clock::now(s, tx);
    let Some(opened) = super::waiting(s, tx.window_key()) else {
        return;
    };
    let shown = approval::Choices {
        can_act: can,
        danger_open: opened.danger_open,
        hide_decline: false,
        armed: opened.readied(clock),
        grants: approval::Grants::All,
    };
    match approval::pick_confirmed(&opened.taken, index, press, shown, false, false) {
        approval::Pick::Nothing | approval::Pick::Unsupported => {}
        approval::Pick::Ready if decline.is_none() => {
            super::arm(opened, Armed::Option(index), clock, tx);
            if press == Press::Assistive {
                crate::source::screen_reader::announce(s, tx, "Press again to answer");
            }
        }
        approval::Pick::Ready | approval::Pick::Answer => {
            opened.armed = None;
            let opening = opened.serial;
            if press == Press::Assistive && decline.is_none() && !s.sample() {
                let Some(card) = s.data.approvals.cards.get(drawn.card()).cloned() else {
                    return;
                };
                let operation = super::bound(
                    s,
                    tx.window_key(),
                    approval::operation(drawn.card(), fleet_secret_card::DECLINE),
                );
                let checked = drawn.clone();
                return super::checked_approval(
                    s,
                    tx,
                    card,
                    operation,
                    move |s, owner| {
                        matches!(&*s.windows.get(owner).dialog, Some(Dialog::Ask(opened))
                        if opened.serial == opening
                        && review(s, opened, s.app_clock_ms()).as_ref() == Some(&checked))
                    },
                    move |s, tx| {
                        activate(
                            s,
                            tx.window_key(),
                            index,
                            drawn,
                            &super::option_key(index),
                            press,
                            None,
                        );
                    },
                );
            }
            activate(
                s,
                tx.window_key(),
                index,
                drawn,
                &super::option_key(index),
                press,
                decline,
            );
        }
    }
}

/// One real press of a fleet card's drawn Decline, on the app's clock read
/// now, never the minute the dialog shows. It goes through the window's
/// gate as the card's `ask.answer` Decline and spends that operation
/// whatever the checks find. Only when the review it was drawn from is
/// still the current one and open on that clock does it hold the filing
/// for the whole app, and then hand its one answer on.
fn activate(
    s: &mut App,
    which: impl Which,
    index: usize,
    drawn: Review,
    control: &str,
    press: Press,
    decline: Option<&super::DeclineOnce>,
) {
    let now = s.app_clock_ms();
    let operation = super::bound(
        s,
        which,
        approval::operation(drawn.card(), fleet_secret_card::DECLINE),
    );
    #[cfg(test)]
    {
        s.panes.ask_dialog.last_answer_operation = Some(operation.clone());
    }
    let current = match &*s.windows.get(which).dialog {
        Some(Dialog::Ask(opened)) => review(s, opened, now),
        _ => None,
    };
    // The filing ends on the clock of the computer that lists it.
    let clock = s.data.approvals.clock_of(drawn.card());
    let valid = current.as_ref() == Some(&drawn) && drawn.open_at(clock.their_time(now));
    let admitted = if let Some(decline) = decline {
        let valid = valid
            && s.data
                .approvals
                .cards
                .get(drawn.card())
                .is_some_and(|card| {
                    decline.names(card, fleet_secret_card::DECLINE, clock.their_time(now))
                });
        valid && s.allows_decline_once(s.windows.id_of(which), control, decline, press)
    } else {
        s.allows_press(which, control, &operation, press)
    };
    if !admitted || !valid {
        return;
    }
    let id = drawn.card().to_owned();
    if s.sample() {
        return super::leave_sample(s, which, &id);
    }
    let Some(card) = s.data.approvals.cards.get(&id).cloned() else {
        return;
    };
    // The handoff reads the clock afresh, and holds the filing first.
    if !drawn.open_at(clock.their_time(s.app_clock_ms())) {
        return;
    }
    let reserved = match held(s, &drawn, &card) {
        Some(Held::Local(key)) => s
            .panes
            .ask_dialog
            .fleet_attempts
            .decline(&key)
            .then_some(Held::Local(key)),
        Some(Held::Paired(key)) => s
            .panes
            .ask_dialog
            .fleet_paired
            .decline(&key)
            .then_some(Held::Paired(key)),
        None => None,
    };
    let Some(reserved) = reserved else {
        return;
    };
    if let Some(opened) = super::waiting(s, which) {
        opened.approval_sending = Some((index, card.round));
        opened.answer_starts();
        *opened.changed.get_mut() = None;
    }
    let here = s.windows.id_of(which);
    super::follow_answer(s, here);
    send(s, here, reserved, Box::new(drawn.hand_off()));
}

/// Hands the Decline to the transport for the computer whose list served
/// the card, once. With none to hand it to, nothing left: the filing is
/// free again, but only for a new press.
fn send(s: &mut App, here: WindowId, reserved: Held, handoff: Box<Handoff>) {
    #[cfg(test)]
    if let Some(wire) = s.panes.ask_dialog.vault_wire.clone()
        && matches!(handoff.review().feed(), Feed::Local { .. })
    {
        let reply = wire(
            alfonso_core::wire::Op::ConsentAnswer,
            handoff.request().body().to_vec(),
        );
        s.panes.ask_dialog.vault_calls.push(Box::pin(async move {
            let reply = reply
                .await
                .unwrap_or_else(|_| Err(CallError::OutcomeUnknown("lost reply".into())));
            VaultReply::Fleet(FleetReply::Decline { handoff, reply })
        }));
        return;
    }
    let sent = match s.live.as_ref() {
        Some(live) => live.send_fleet_decline(&mut s.data, handoff),
        None => Err(handoff),
    };
    let Err(handoff) = sent else {
        return;
    };
    match reserved {
        Held::Local(key) => s.panes.ask_dialog.fleet_attempts.undecline(&key),
        Held::Paired(key) => s.panes.ask_dialog.fleet_paired.undecline(&key),
    }
    let review = handoff.review();
    alfonso_core::log_line!(
        "fleet decline not handed on: {}",
        crate::source::no_notice_link()
    );
    let which = super::holder_or(s, review.card(), here);
    let (id, round) = (review.card().to_owned(), review.round().unwrap_or_default());
    super::apply_approval_outcome(s, which, &id, round, super::not_answered(), false, false);
}

/// Approvals' reply to the Decline `handoff` sent. Only a record of the
/// very filing declined, as sent on its route, settles its card; an ending
/// it proves says so on the card; a refusal alone in its reply, or a
/// transport that proved the answer never left, says why on the card,
/// with nothing offered again; anything else says nothing and offers
/// nothing more, and is kept for the read that alone may tell what became
/// of it.
pub(super) fn returned(
    s: &mut App,
    here: WindowId,
    handoff: Handoff,
    reply: &Result<Vec<u8>, CallError>,
) {
    let review = handoff.review();
    let (id, round) = (review.card().to_owned(), review.round().unwrap_or_default());
    let which = super::holder_or(s, &id, here);
    let original = still_the_filing(s, which, review);
    let returned = handoff.returned(reply);
    if matches!(&returned, Declined::Taken) {
        super::speak_accepted(s, &id, round);
    }
    let outcome = match (returned, reply) {
        (Declined::Taken, _) if original => approval::outcome(Ok(Answered::Taken)),
        (Declined::Ended(words), _) if original => approval::outcome(Ok(Answered::Closed(words))),
        (Declined::Refused(words), _) if original => not_taken(words),
        (Declined::NotSent, Err(error)) if original => {
            not_taken(alfonso_core::wire::out_of_reach("cingulate", error))
        }
        (Declined::Unproven, _) => {
            super::uncertain(s, &id, round);
            // Only the filing's own list, read over the route the Decline
            // went over, may yet tell what became of it.
            let target = Target::new(review.card(), review.filing());
            let route = Route::of(review.feed());
            s.panes.ask_dialog.fleet_unresolved.hold(handoff);
            if let Some(route) = route {
                super::fleet_readback::start(s, target, route, true);
            }
            return quiet(s, which, &id, round);
        }
        // What came back is about a filing the card no longer is: it says
        // nothing on, and settles nothing of, the card listed now.
        _ => return quiet(s, which, &id, round),
    };
    super::apply_approval_outcome(s, which, &id, round, outcome, false, false);
}

/// The card stays, saying `words`; nothing is offered again on it.
fn not_taken(words: String) -> approval::Outcome {
    approval::Outcome {
        settled: false,
        dialog: Err(Refused::new(words)),
    }
}

/// Whether the card `review` declined is still the one listed under its
/// id on its route, and the one the window holding it shows, or is gone
/// from both: a card that replaced it under the same id is neither.
fn still_the_filing(s: &App, which: WindowId, review: &Review) -> bool {
    let same = |card: &Card| card.fleet.as_deref() == Some(review.filing());
    let serving = match review.feed() {
        Feed::Local { .. } => None,
        Feed::Paired { computer, .. } => Some(computer.as_str()),
    };
    let listed = match s.data.approvals.cards.get(review.card()) {
        None => true,
        Some(card) => same(card) && s.data.approvals.computer_of(&card.id) == serving,
    };
    let shown = sender::in_window(&s.windows, which, review.card())
        .is_none_or(|opened| opened.approval_card.borrow().as_ref().is_none_or(same));
    listed && shown
}

/// Ends the sending row of the card `id` names, saying nothing on it:
/// nobody can tell yet what became of the Decline, and nothing more is
/// sent for the filing.
fn quiet(s: &mut App, which: WindowId, id: &str, round: u64) {
    if let Some(opened) =
        super::sending(s, which, id).filter(|opened| opened.approval_round == Some(round))
    {
        opened.approval_sending = None;
        opened.exchange.sending = false;
    }
}

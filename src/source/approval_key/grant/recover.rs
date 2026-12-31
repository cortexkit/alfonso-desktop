//! What follows an answer that may have arrived at the filing computer
//! without this computer hearing back: the one card read the rules allow
//! without a press, and Check again, a press that only reads.
//!
//! The driver follows every answer it handed to the connection, by the
//! card's answer slot, from then until the rules say the slot came free,
//! became final, or was dropped at its deadline. That outlives the review
//! it was sent from: closing the dialog doesn't stop the one card read the
//! answer gets by itself. A read only tells the rules where the card stands,
//! and they alone free or settle the slot. Only one thing is ever sent again,
//! by a press of Check again: an answer that never left because the vault,
//! which is asked first, didn't say whether it granted.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use alfonso_core::clock::Zone;
use alfonso_core::gate::Press;
use alfonso_core::grant_approval::{
    Current, SendContext, SlotPhase, StatusContext, StatusRead, StatusResult,
};
use alfonso_core::wire::consent::Card;

use super::{
    AnswerSpeech, Attempt, Drawn, Driver, Found, Held, Live, Stage, Staged, Status, answer_label,
    next_number, route_conn,
};
use crate::shown::Shown;
use crate::source::Out;
use crate::state::{App, WindowId};

/// A card's answer slot: the computer that filed it, and its id.
pub(super) type Slot = (String, String);

/// An answer this computer handed to the connection, followed until its
/// slot comes free, becomes final or is dropped.
pub(super) struct Recovery {
    /// The attempt the answer was sent under.
    attempt: u64,
    decision: Option<super::Decision>,
    /// The card exactly as the review that sent the answer showed it. Check
    /// again is offered only where a window shows this very card.
    card: Card,
    /// The card read under way for this answer, by its number: the one the
    /// rules allow by themselves, or one Check again asked for.
    read: Option<u64>,
    /// While the answer is unconfirmed and no read is under way, a number
    /// new each time it became so. Every Check again offered for it is drawn
    /// under that number, so one offered before a failed read never counts
    /// after it.
    round: Option<u64>,
}

/// Check again as one window offers it.
pub(super) struct Offer {
    slot: Slot,
    round: u64,
    control: CheckAgain,
}

/// Check again as a window draws it: the window by the number the rules
/// know it by, the dialog opening it was drawn in, how many times that
/// window had left a page or covered a dialog by then, and a number no
/// other Check again has had. A press acts only while all of them still
/// hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CheckAgain {
    pub(crate) window: u64,
    pub(crate) serial: u64,
    pub(crate) departures: u64,
    pub(crate) token: u64,
}

/// A card read that came back, or whose task ended without a reply, kept
/// for the driver's next poll.
pub(super) struct StagedRead {
    pub(super) of: Of,
    pub(super) read: u64,
    pub(super) result: Option<StatusResult>,
}

/// What a card is read for.
pub(super) enum Of {
    /// Where the answer sent under `attempt` stands.
    Answer { slot: Slot, attempt: u64 },
    /// What a review rests on ([`super::reread`]).
    Review,
}

/// Starts following the answer that the review `found` sent under
/// `attempt`. A card on this computer's own list whose computer isn't known
/// has no slot to follow.
pub(super) fn follow(
    recovering: &mut BTreeMap<Slot, Recovery>,
    found: &Found,
    attempt: u64,
    decision: Option<super::Decision>,
) {
    let Some(computer) = &found.computer else {
        return;
    };
    recovering.insert(
        (computer.clone(), found.id.clone()),
        Recovery {
            attempt,
            decision,
            card: found.card.clone(),
            read: None,
            round: None,
        },
    );
}

/// Follows each answer from before the app started whose card is served again
/// unchanged, as one whose delivery isn't finished: every window that shows
/// the card offers Check again for it.
pub(super) fn take_back(driver: &mut Driver, current: &Current<'_, Zone>) {
    for slot in driver.rules.take_back(current) {
        if let Some(card) = current.approvals.cards.get(&slot.1) {
            let recovery = Recovery {
                attempt: next_number(),
                decision: None,
                card: card.clone(),
                read: None,
                round: None,
            };
            driver.recovering.insert(slot, recovery);
        }
    }
}

/// Finishes each card read that came back, with the owners in `owners` as
/// they are now, starts the one read each newly uncertain answer gets by
/// itself, and lets go of every answer whose slot no longer leaves it in
/// doubt. Whether the cards the app shows changed.
pub(super) fn reads(
    driver: &mut Driver,
    live: &Live,
    owners: &mut StatusContext<'_, Zone>,
    now: i64,
    declarations: alfonso_core::wire::consent::Features,
) -> bool {
    let mut changed = false;
    for staged in std::mem::take(&mut driver.reads) {
        // The rules decide whether a read still counts: one begun for an
        // earlier attempt, or before the answer was lost, changes no slot.
        if let Some(result) = staged.result {
            changed |= driver.rules.status_finished(owners, now, result) == Some(true);
        }
        if let Of::Answer { slot, attempt } = &staged.of
            && let Some(recovery) = driver.recovering.get_mut(slot)
            && recovery.attempt == *attempt
            && recovery.read == Some(staged.read)
        {
            recovery.read = None;
        }
    }
    for (slot, recovery) in &mut driver.recovering {
        if recovery.read.is_some()
            || driver.rules.slot_phase(&slot.0, &slot.1) != Some(SlotPhase::Checking)
        {
            continue;
        }
        // At most once for each uncertain answer. While its computer isn't
        // connected nothing is sent and the read stays due.
        if let Some(read) = driver
            .rules
            .begin_automatic_status(owners, now, &slot.0, &slot.1)
        {
            recovery.read = Some(live.read_grant_card(
                read,
                Of::Answer {
                    slot: slot.clone(),
                    attempt: recovery.attempt,
                },
                declarations,
            ));
        }
    }
    // After every read, failed read or read never sent, where each answer
    // stands is the slot's phase as the rules have it now.
    let rules = &driver.rules;
    driver
        .recovering
        .retain(|slot, recovery| match rules.slot_phase(&slot.0, &slot.1) {
            Some(SlotPhase::Reserved | SlotPhase::Outstanding | SlotPhase::Checking) => {
                recovery.round = None;
                true
            }
            Some(SlotPhase::Unconfirmed | SlotPhase::Unfinished) => {
                // Check again isn't offered where its press could read
                // nothing.
                if recovery.read.is_some() || !rules.status_reaches(owners, &slot.0, &slot.1) {
                    recovery.round = None;
                } else if recovery.round.is_none() {
                    recovery.round = Some(next_number());
                }
                true
            }
            // Free again, final, or dropped at its deadline: nothing is left
            // to check, and only a fresh press may answer a card that is free.
            Some(SlotPhase::Free | SlotPhase::Settled) | None => false,
        });
    changed
}

/// Works out which windows offer Check again: each whose review shows the
/// very card of an unconfirmed answer with no read under way, while a read
/// could go out. A window keeps the number its offer was drawn under until the answer becomes
/// unconfirmed anew, or that window's dialog was opened, covered or left
/// again since.
pub(super) fn offer(driver: &mut Driver) {
    let Driver {
        held,
        recovering,
        offers,
        ..
    } = driver;
    offers.retain(|window, _| held.contains_key(window));
    for (&window, held) in held.iter() {
        let found = &held.found;
        let wanted = found.computer.as_ref().and_then(|computer| {
            let slot = (computer.clone(), found.id.clone());
            let recovery = recovering.get(&slot)?;
            let round = recovery.round.filter(|_| recovery.card == found.card)?;
            Some((slot, round))
        });
        let Some((slot, round)) = wanted else {
            offers.remove(&window);
            continue;
        };
        let kept = offers.get(&window).is_some_and(|offer| {
            offer.slot == slot
                && offer.round == round
                && offer.control.serial == found.serial
                && offer.control.departures == found.departures
        });
        if !kept {
            let control = CheckAgain {
                window,
                serial: found.serial,
                departures: found.departures,
                token: next_number(),
            };
            offers.insert(
                window,
                Offer {
                    slot,
                    round,
                    control,
                },
            );
        }
    }
}

/// What the review held in `window` draws, with Check again where that
/// window offers it, and "Checking" exactly while a read for its answer is
/// under way, which the rules' phase alone doesn't say.
///
/// The slot is the filing computer's and the id's, so a request filed anew
/// under the same id finds it still holding the answer sent to the earlier
/// one. How that answer stands, and any read of it, are the earlier card's:
/// the new card's review draws nothing of them, and with no row to press it
/// says it can't be answered here.
pub(super) fn dressed(mut drawn: Drawn, window: u64, held: &Held, driver: &Driver) -> Drawn {
    let recovery = held.found.computer.as_ref().and_then(|computer| {
        driver
            .recovering
            .get(&(computer.clone(), held.found.id.clone()))
    });
    if recovery.is_some_and(|recovery| recovery.card != held.found.card) {
        drawn.status = None;
        drawn.check_again = None;
        return drawn;
    }
    match recovery.map(|recovery| recovery.read.is_some()) {
        Some(true) if drawn.status == Some(Status::Unconfirmed) => {
            drawn.status = Some(Status::Checking);
        }
        // The read is still due: the card's computer isn't connected.
        Some(false) if drawn.status == Some(Status::Checking) => {
            drawn.status = Some(Status::Unconfirmed);
        }
        _ => {}
    }
    drawn.check_again = driver.offers.get(&window).map(|offer| offer.control);
    drawn
}

/// Whether a press of Check again drawn as `control` may read: the window
/// it was drawn in still shows exactly that review in the same opening,
/// and offers exactly that Check again; its answer is still unconfirmed
/// with no read under way; and the press is one the window's gate counts.
/// The gate is only consulted: Check again writes nothing, so it spends no
/// authorization and asks for no confirmation.
fn offered(s: &App, which: WindowId, press: Press, control: &CheckAgain) -> bool {
    if s.windows.number(which) != control.window {
        return false;
    }
    let Some(window) = s.windows.find(which) else {
        return false;
    };
    let driver = &s.data.approval_keys.grant;
    let (Some(offer), Some(held)) = (
        driver.offers.get(&control.window),
        driver.held.get(&control.window),
    ) else {
        return false;
    };
    let Some(recovery) = driver.recovering.get(&offer.slot) else {
        return false;
    };
    offer.control == *control
        && held.found.serial == control.serial
        && held.found.departures == control.departures
        && held.shown_in(s, window)
        && recovery.card == held.found.card
        && recovery.read.is_none()
        && recovery.round == Some(offer.round)
        && matches!(
            driver.rules.slot_phase(&offer.slot.0, &offer.slot.1),
            Some(SlotPhase::Unconfirmed | SlotPhase::Unfinished)
        )
        && window.gate.check_press(press, crate::gate::now(s)).is_ok()
}

/// A press of Check again drawn as `control` in the window `which`: one
/// more card read for its unconfirmed answer, over the connection there is
/// now to the computer that answer went to. Where the vault may have granted
/// and Approvals was told nothing, it instead sends the very bytes of that
/// delivery again: the vault answers them as it did before, and then the
/// answer goes. With that computer gone since the button was drawn nothing is
/// sent and the answer stays unconfirmed. While the read is under way no
/// window offers Check again.
pub(crate) fn check_again(s: &mut App, which: WindowId, press: Press, control: CheckAgain) {
    if !offered(s, which, press, &control) {
        return;
    }
    let clock = s.app_clock_reader();
    let now = clock();
    let zone = s.zone();
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let data = &mut s.data;
    let declarations = data.approval_declarations();
    let device = data.approval_keys.current_device();
    let routes = live.routes(
        &data.sign_ins_transport_epoch,
        Shown::peek(&data.computers),
        Shown::peek(&data.computer_bindings),
        device.as_ref(),
    );
    let keys = &mut data.approval_keys;
    let registration = &keys.registration;
    let driver = &mut keys.grant;
    let Some(slot) = driver
        .offers
        .get(&control.window)
        .map(|offer| offer.slot.clone())
    else {
        return;
    };
    if driver.rules.slot_phase(&slot.0, &slot.1) == Some(SlotPhase::Unfinished) {
        let current = Current {
            approvals: &data.approvals,
            registration,
            routes: &routes,
            zone: &zone,
            now_ms: now,
        };
        send_again(live, driver, &current, &clock, &control, &slot);
        driver.due = true;
        s.wake_for_poll();
        return;
    }
    let read = {
        // Starting a read only notes that it was issued; no card it shows
        // changes until its reply is applied.
        let mut owners = StatusContext {
            approvals: Shown::quiet(&mut data.approvals),
            registration,
            routes: &routes,
            zone: &zone,
        };
        driver
            .rules
            .begin_status(&mut owners, now, &slot.0, &slot.1)
    };
    match (read, driver.recovering.get_mut(&slot)) {
        (Some(read), Some(recovery)) => {
            recovery.read = Some(live.read_grant_card(
                read,
                Of::Answer {
                    slot: slot.clone(),
                    attempt: recovery.attempt,
                },
                declarations,
            ));
            recovery.round = None;
            driver.offers.retain(|_, offer| offer.slot != slot);
        }
        (Some(_), None) => {}
        (None, _) => alfonso_core::log_line!(
            "grant answer: Check again found no route to read the card over; nothing was sent"
        ),
    }
    driver.due = true;
    s.wake_for_poll();
}

/// Sends the unfinished delivery in `slot` once more, for the review that
/// drew `control`.
fn send_again(
    live: &Live,
    driver: &mut Driver,
    current: &Current<'_, Zone>,
    clock: &dyn Fn() -> i64,
    control: &CheckAgain,
    slot: &Slot,
) {
    let Some(conn) = route_conn(current.approvals, current.routes, &slot.1) else {
        return;
    };
    let context = SendContext {
        approvals: current.approvals,
        registration: current.registration,
        routes: current.routes,
        zone: current.zone,
    };
    let attempt = next_number();
    let sent = live.resend_grant_answer(&context, &mut driver.rules, conn, slot, attempt, clock);
    let Some(settled) = sent else {
        alfonso_core::log_line!("grant answer: Check again found the card changed; nothing sent");
        return;
    };
    if let Some(held) = driver.held.get_mut(&control.window) {
        let decision = driver
            .recovering
            .get(slot)
            .and_then(|recovery| recovery.decision);
        held.attempt = Some(Attempt {
            id: attempt,
            stage: Stage::Sent,
            decision,
        });
        if let Some(decision) = decision {
            let label = answer_label(&held.found.card, decision, current.zone);
            driver
                .submitted
                .insert(attempt, AnswerSpeech::new(control.window, label, clock()));
        }
        held.note = None;
    }
    if let Some(recovery) = driver.recovering.get_mut(slot) {
        recovery.attempt = attempt;
        recovery.round = None;
    }
    driver.offers.retain(|_, offer| offer.slot != *slot);
    driver.staged.extend(settled.map(|completion| Staged {
        attempt,
        completion,
    }));
}

impl Live {
    /// Runs `read` once on this connection's runtime. Its reply, or word
    /// that its task ended without one, is kept for the next poll with what
    /// it is `of`. Returns the number the read goes by.
    pub(super) fn read_grant_card(
        &self,
        read: StatusRead,
        of: Of,
        declarations: alfonso_core::wire::consent::Features,
    ) -> u64 {
        let number = next_number();
        // The promise to report is made before the read is handed over, so
        // a read aborted before it runs, or whose task panics, is still
        // heard of.
        let reading = Reading {
            read: Some(Box::pin(read.run_with(declarations))),
            report: Some(ReadReport {
                out: self.out.clone(),
                of,
                read: number,
            }),
        };
        self.runtime.spawn(reading);
        number
    }
}

/// A card read under way, and the promise to tell the app how it ended.
struct Reading {
    read: Option<Pin<Box<dyn Future<Output = StatusResult> + Send>>>,
    report: Option<ReadReport>,
}

/// The promise to hand the app one end of the read numbered `read`.
struct ReadReport {
    out: Out,
    of: Of,
    read: u64,
}

impl ReadReport {
    fn send(self, result: Option<StatusResult>) {
        let Self { out, of, read } = self;
        out.change_at(move |data, _| {
            data.approval_keys
                .grant
                .reads
                .push(StagedRead { of, read, result });
        });
    }
}

impl Future for Reading {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let Some(read) = self.read.as_mut() else {
            return Poll::Ready(());
        };
        let Poll::Ready(result) = read.as_mut().poll(cx) else {
            return Poll::Pending;
        };
        self.read = None;
        if let Some(report) = self.report.take() {
            report.send(Some(result));
        }
        Poll::Ready(())
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        // The unfinished read goes first: dropping it tells the rules that
        // an answer's one read by itself is used up, which the report then
        // finds.
        drop(self.read.take());
        if let Some(report) = self.report.take() {
            report.send(None);
        }
    }
}

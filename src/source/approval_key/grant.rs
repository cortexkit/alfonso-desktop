//! Answering a permission review from the window that shows it.
//!
//! One driver, held by [`ApprovalKeys`], keeps the grant answer rules
//! (`alfonso_core::grant_approval`) for every window. In each poll it keeps
//! an opening only for the review on top of an on-screen window that may
//! answer, prepares one press for each decision the rules offer, and works
//! out what each window's review draws ([`Drawn`]). A draw reads only that;
//! it never asks the rules.
//!
//! A press reaches the rules through the computer check's shared path
//! (`screen_reader::perform_grant`), which authorizes it at the window's
//! gate and hands the gate to the rules, which spend it once. A press that
//! isn't the person's own pointer or keyboard first waits for the computer
//! check, with the rows still drawn under the same bindings; anything it
//! reviewed changing meanwhile ends that wait. An Allow is
//! first signed off the window's thread after this computer's own check of
//! the person, once for the whole card, and the signature is kept for the
//! next poll, which checks it against everything the press was for before
//! sending it. A card with several things to sign is read again before that
//! check ([`reread`]). The answer is
//! then sent once, to the computer that filed the card, and what comes back
//! is kept for the next poll to act on. Nothing here sends again by itself.
//! An answer that may have arrived without this computer hearing back is
//! followed until the rules say where its card stands ([`recover`]).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use alfonso_core::approval_registration::first_allow::Carried;
use alfonso_core::approval_registration::{GrantSetupAction, LiveRoutes as _};
use alfonso_core::clock::Zone;
use alfonso_core::gate::Operation;
use alfonso_core::grant_approval::{
    AllowRegistration, AnswerOutcome, AnswerRequest, ConfirmationFacts, Current, Decision, Filing,
    Intent, Opening, Refusal, Reviewed, Rules, SendContext, SignError, SigningResult, SlotPhase,
    Started, StatusContext,
};
use alfonso_core::model::Model;
use alfonso_core::panes::approval_key::first_allow::{Step, TWICE};
use alfonso_core::wire::consent::Card;
use alfonso_core::wire::consent::observation::{GrantReadMark, GrantVisitMarker};
use chrono::{DateTime, Offset, TimeZone};
use tokio::task::AbortHandle;

use super::{ApprovalKeys, Live, store};
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::source::Data;
use crate::source::reach::WritePlace;
use crate::source::screen_reader::Target;
use crate::state::window::WindowState;
use crate::state::{App, WindowId};

mod recover;
mod reread;
mod send;
pub(super) mod setup;
mod sign;

pub(crate) use recover::{CheckAgain, check_again};
pub(crate) use setup::Setup;
pub(super) use setup::StatusDemand;

/// What the footer of a permission review says besides its rows, or
/// instead of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    /// Which computer filed the card is still being proved.
    Proving,
    /// Only Decline is offered.
    DeclineOnly,
    /// A press was spent and its answer is being prepared.
    Waiting,
    /// The same for a card with several signed records.
    Verifying,
    /// The computer that filed a card with several things to sign doesn't
    /// take one signature for all of them, so only Decline is offered.
    NeedsUpdate,
    /// The answer was handed to the connection and hasn't come back.
    Sending,
    /// Nothing was sent for the last press.
    NotSent,
    /// The filing computer refused this review's answer.
    Refused,
    /// The answer may have arrived and is being checked.
    Checking,
    /// The answer may have arrived and couldn't be confirmed.
    Unconfirmed,
    /// The card's answer is final.
    Settled,
    /// The check for a card with several records was cancelled or failed, so
    /// none of its permissions was approved.
    NothingApproved,
    /// A card with several records changed while its check was open.
    Changed,
    /// The vault of the card's computer didn't grant what the card asks of
    /// it, for the reason in these words. Nothing was approved.
    VaultRefused(&'static str),
    /// The person couldn't be asked just now. Another press may go through.
    CantConfirm,
    /// Their account on this computer has no password to ask them for.
    NoPassword,
    /// This computer's key doesn't sign this request.
    OnPhone,
}

impl Status {
    pub(crate) fn words(self) -> &'static str {
        use alfonso_core::panes::ask_dialog::approval::permission::{
            ANSWERED, CHANGED, CHECKING, NEEDS_UPDATE, NOTHING_APPROVED, VERIFYING,
        };
        match self {
            Self::Proving => CHECKING,
            Self::DeclineOnly => "Approval isn’t available.",
            Self::Waiting => alfonso_core::panes::computer_check::WAITING,
            Self::Verifying => alfonso_core::panes::computer_check::waiting_with(VERIFYING),
            Self::NeedsUpdate => NEEDS_UPDATE,
            Self::Sending => "Sending the answer…",
            Self::NotSent => "The answer wasn’t sent.",
            Self::Refused => "The answer was not accepted.",
            Self::Checking => "Checking the answer…",
            Self::Unconfirmed => "The answer isn’t confirmed.",
            Self::Settled => ANSWERED,
            Self::NothingApproved => NOTHING_APPROVED,
            Self::Changed => CHANGED,
            Self::VaultRefused(why) => why,
            Self::CantConfirm => alfonso_core::panes::approval_key::CANT_CONFIRM_NOW,
            Self::NoPassword => alfonso_core::panes::approval_key::vault_kept::NO_PASSWORD,
            Self::OnPhone => alfonso_core::wire::consent::ON_YOUR_PHONE,
        }
    }
}

fn answer_label(card: &Card, decision: Decision, zone: &Zone) -> String {
    use alfonso_core::panes::ask_dialog::approval::permission as words;
    if card.is_grant() {
        return match decision {
            Decision::Allow => words::project(card.grant_review().map(|review| &**review), zone)
                .map_or_else(|_| "Allow".into(), |view| view.grant_label.into_owned()),
            Decision::Decline => words::DECLINE.into(),
        };
    }
    let (effect, default) = match decision {
        Decision::Allow => ("grant", "Approve"),
        Decision::Decline => ("decline", words::DECLINE),
    };
    card.options
        .iter()
        .find(|option| option.effect == effect)
        .map_or(default, |option| option.label.as_str())
        .to_owned()
}

/// What one window's permission review draws for answering, as the last
/// poll that had cause to work it out found it. Each row is drawn under its
/// binding, a number no other press has had, and a press names the binding
/// it was drawn under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Drawn {
    /// The opening of the dialog this belongs to ([`crate::panes::ask_dialog::Opened::serial`]).
    pub(crate) serial: u64,
    /// The record actually picked when this footer was prepared, if any.
    pub(crate) record: Option<String>,
    pub(crate) allow: Option<u64>,
    pub(crate) decline: Option<u64>,
    pub(crate) status: Option<Status>,
    /// Proof or registration is still being read. Draw an inert answer in
    /// the slot without giving it any of the bindings used for a press.
    pub(crate) preparing: bool,
    /// The words of a held vault's line when `status` is [`Status::NotSent`].
    /// Held words need the paired computer's name and this app's fingerprint
    /// there, which a fixed `Status` string can't carry.
    pub(crate) vault_hold: Option<String>,
    /// Check again, offered instead of the rows while an answer this
    /// computer sent can't be confirmed.
    pub(crate) check_again: Option<CheckAgain>,
    pub(crate) setup: Option<Setup>,
    /// The setup under way is Set up again, which a screen reader names.
    pub(crate) setup_again: bool,
    pub(crate) setup_binding: Option<u64>,
    /// A first Allow, whose press sets this computer's approvals up as well.
    pub(crate) first: Option<First>,
}

/// What a review draws of a first Allow ([`super::first_allow`]). Its line
/// always stands in the same place, below the answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum First {
    /// The setup offered stands as the review's own Allow. The line says
    /// what the press will ask, or why the last one sent nothing.
    Offered(String),
    /// One runs, pressed on this very review: the answers stay in place and
    /// take no press.
    Running(Step),
    /// One ended after the key was registered: the ordinary answers, and why
    /// nothing was sent.
    Over(String),
}

/// A press on one of a review's rows: the window it was drawn in, by the
/// number core's rules know it by, and the row's binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GrantPress {
    pub(crate) window: u64,
    pub(crate) binding: u64,
}

/// The one driver of the grant answer rules for every window.
#[derive(Default)]
pub(crate) struct Driver {
    rules: Rules,
    /// Each window whose top dialog is a permission review it may answer,
    /// by the window's number.
    held: BTreeMap<u64, Held>,
    /// Completions waiting for the next poll, which alone acts on them.
    staged: Vec<Staged>,
    // The receipt belongs to the press even if its window no longer shows
    // the review by the time the connection answers.
    submitted: BTreeMap<u64, AnswerSpeech>,
    /// Card reads that ended, waiting for the next poll in the same way.
    reads: Vec<recover::StagedRead>,
    /// Each answer handed to the connection whose card's slot still holds
    /// it, by that slot, whether or not a window shows the card now.
    recovering: BTreeMap<recover::Slot, recover::Recovery>,
    /// Each window offering Check again, by the window's number.
    offers: BTreeMap<u64, recover::Offer>,
    /// Something only this driver knows of changed (a press was spent, the
    /// timer fired), so the next poll works the rows out again.
    due: bool,
    /// What the last poll that worked the rows out saw.
    seen: Option<Seen>,
    timer: Option<Timer>,
    /// The registration slot distinguishes a partial key from no key;
    /// the ordinary Computers display groups both under Missing.
    pub(super) key_half_made: bool,
    /// The Credential Vault had no key left to sign with, so what this
    /// computer can do has to be read again.
    key_gone: bool,
    /// How many times a poll worked the rows out.
    #[cfg(test)]
    pub(crate) projections: usize,
}

/// The review in one window, from the moment the driver found it there
/// until that window shows anything else.
struct Held {
    found: Found,
    opening: Option<Opening>,
    allow: Option<Row>,
    decline: Option<Row>,
    /// The press spent here whose answer hasn't come back.
    attempt: Option<Attempt>,
    /// The computer check an assisted press on one of the rows is waiting
    /// for. The rows stay drawn under the same bindings meanwhile.
    check: Option<CheckWait>,
    note: Option<Note>,
    setup: setup::Readiness,
    /// A read of the card that is out for this review.
    reading: Option<reread::Reading>,
    /// The card is to be read once more ([`reread`]).
    reread_due: bool,
    /// See [`Status::NeedsUpdate`].
    needs_update: bool,
}

/// A computer check opened for a press on the row drawn under `binding`,
/// by the number the check opened as.
#[derive(Clone, Copy)]
struct CheckWait {
    serial: u64,
    binding: u64,
    /// The review showed approval setup when the check opened.
    setup: bool,
}

/// The dialog a review was found in, exactly: any difference ends it.
struct Found {
    serial: u64,
    /// How many times the window had left a page or opened a dialog over
    /// another. A cover and its closing leave the same dialog on top, but
    /// what the person saw in between ended the review.
    departures: u64,
    /// The version of the window's menu, which any menu opening moves.
    menu: u64,
    id: String,
    place: WritePlace,
    card: Card,
    /// The computer whose answer slot the card has: the filing computer, or
    /// this one for a card on its own list.
    computer: Option<String>,
    /// Whether the page shows all that an Allow signs. A permission's always
    /// does; an automation's lists its keys and connections only once they
    /// were matched to the computer that holds the card.
    whole: bool,
    /// The record an Allow signs, on a card that offers a choice of them, and
    /// whether the person picked it. While they pick a duration that no record
    /// is behind, the review is held for the first one: whether this
    /// computer's approvals are set up is then known, and the card has its
    /// room for saying so, before a record is picked.
    pick: Option<(String, bool)>,
}

/// [`Found`] as a window shows it now, borrowed.
struct Probe<'a> {
    serial: u64,
    departures: u64,
    menu: u64,
    id: &'a str,
    place: &'a WritePlace,
    card: &'a Card,
    computer: Option<&'a str>,
    whole: bool,
    pick: Option<(&'a str, bool)>,
}

impl Probe<'_> {
    fn is(&self, found: &Found) -> bool {
        self.serial == found.serial
            && self.departures == found.departures
            && self.menu == found.menu
            && self.id == found.id
            && *self.place == found.place
            && *self.card == found.card
            && self.computer == found.computer.as_deref()
            && self.whole == found.whole
            && self.pick == found.pick.as_ref().map(|(id, by)| (id.as_str(), *by))
    }

    fn owned(&self) -> Found {
        Found {
            serial: self.serial,
            departures: self.departures,
            menu: self.menu,
            id: self.id.to_owned(),
            place: self.place.clone(),
            card: self.card.clone(),
            computer: self.computer.map(str::to_owned),
            whole: self.whole,
            pick: self.pick.map(|(id, by)| (id.to_owned(), by)),
        }
    }
}

/// The review on top of `window`, a permission's or an automation's, while
/// that window may answer it: on screen, not driven by a script, no menu open over it, the dialog
/// still showing the card listed under its id, and the card held where the
/// dialog answers it (this computer's own list, or the paired computer that
/// filed it, over the link it is read through now).
fn probe<'a>(s: &'a App, window: &'a WindowState) -> Option<Probe<'a>> {
    if !window.on_screen || window.gate.looks_only() || Shown::peek(&window.menu).is_some() {
        return None;
    }
    let Some(Dialog::Ask(opened)) = Shown::peek(&window.dialog) else {
        return None;
    };
    let place = opened.permission_place(s)?;
    let data = &s.data;
    let id = opened.id.as_str();
    let card = data.approvals.cards.get(id)?;
    let computer = match (data.approvals.computer_of(id), place) {
        (None, WritePlace::Here) => super::card_demand::local_computer(data),
        (Some(origin), WritePlace::Paired { fingerprint, .. })
            if origin == fingerprint && place.link_current(data) =>
        {
            Some(origin)
        }
        _ => return None,
    };
    let pick = match card.offers_records() {
        true => Some(opened.offered_record(s)?),
        false => None,
    };
    Some(Probe {
        serial: opened.serial(),
        departures: window.departures,
        menu: Shown::version(&window.menu),
        id,
        place,
        card,
        computer,
        // Another answer to the same card, by one of its short durations or
        // its Decline, leaves nothing for a record to answer.
        whole: match pick {
            Some(_) => !crate::panes::ask_dialog::answers_otherwise(s, card),
            None => opened.shows_all_signed(card),
        },
        pick,
    })
}

/// Whether the poll can prepare a review that the window has just opened.
/// A window with no live source or no review the poll can hold has nothing
/// to wait for.
pub(crate) fn can_prepare(s: &App, which: WindowId) -> bool {
    s.live.is_some() && probe(s, s.windows.get(which)).is_some()
}

struct Row {
    binding: u64,
    decision: Decision,
    intent: Intent,
}

#[derive(Clone, Copy)]
struct Attempt {
    id: u64,
    stage: Stage,
    decision: Option<Decision>,
}

struct AnswerSpeech {
    window: u64,
    label: String,
    waiting_at: Option<i64>,
}

impl AnswerSpeech {
    fn new(window: u64, label: String, now: i64) -> Self {
        Self {
            window,
            label,
            waiting_at: Some(now.saturating_add(1_000)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// The card is being read again before the person is asked.
    Reading,
    /// The person is being asked to confirm an Allow, which is then signed.
    Signing,
    /// Another window of this app became active while the Allow was being
    /// signed, which ended it: its signature, if one still comes, is never
    /// sent.
    Cancelled,
    /// The answer was handed to the connection.
    Sent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Note {
    NotSent,
    /// The card's computer holds its vault back from this app. It stands in
    /// [`Status::NotSent`]'s place in the footer, with [`Drawn::vault_hold`]'s
    /// words, and like any note is replaced by the next press.
    VaultHeld,
    /// [`Status::NothingApproved`].
    NothingApproved,
    /// [`Status::Changed`].
    Changed,
    /// A computer check opened while the review showed approval setup, and
    /// ended before its answer started. The next poll shows setup again if
    /// the registration still calls for it, and otherwise says
    /// [`Self::NotSent`].
    BackedOut,
    /// [`Status::VaultRefused`].
    VaultRefused(&'static str),
    /// Why the Credential Vault, which keeps this computer's key, didn't sign.
    Unsigned(Status),
    /// Kept until this review ends: its rows don't come back.
    Refused,
}

/// A result kept for the next poll, named by the attempt it belongs to.
pub(super) struct Staged {
    attempt: u64,
    completion: Completion,
}

pub(super) enum Completion {
    /// What the signer gave for an Allow, not yet checked by the rules.
    Signed(SigningResult),
    Answered(AnswerOutcome, Filing),
    /// The task signing or sending the answer ended without a result.
    Dropped,
}

/// What a recheck depends on besides the driver's own state.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Seen {
    approvals: u64,
    keys: u64,
    computers: u64,
    bindings: u64,
    epoch: Option<u64>,
    zone: (bool, i32),
}

/// One sleep until the earliest moment the rules' facts change by
/// themselves.
struct Timer {
    at: i64,
    /// When the sleep ends, on the computer's steady clock.
    wakes: Instant,
    task: AbortHandle,
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn next_number() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Held {
    fn new(found: Found) -> Self {
        Self {
            found,
            opening: None,
            allow: None,
            decline: None,
            attempt: None,
            check: None,
            note: None,
            setup: setup::Readiness::default(),
            reading: None,
            reread_due: true,
            needs_update: false,
        }
    }

    fn take_row(&mut self, binding: u64) -> Option<Row> {
        [&mut self.allow, &mut self.decline]
            .into_iter()
            .find(|row| row.as_ref().is_some_and(|row| row.binding == binding))
            .and_then(Option::take)
    }

    fn clear_rows(&mut self) {
        self.allow = None;
        self.decline = None;
    }

    /// Opens the review again if the rules retired its opening while the
    /// dialog stayed, then keeps each still valid press and prepares one for
    /// each decision the rules offer that has none. Nothing is offered while
    /// an answer to the card is under way or uncertain, or once this review's
    /// answer was refused.
    fn refresh(&mut self, rules: &mut Rules, current: &Current<'_, Zone>, window: u64) {
        // An Allow whose reservation the rules gave back while it was being
        // signed (the card or the key changed) can no longer be sent.
        let reserved = self.phase(rules) == Some(SlotPhase::Reserved);
        match self.attempt.map(|attempt| attempt.stage) {
            Some(Stage::Signing) if !reserved => {
                if let Some(attempt) = &mut self.attempt {
                    attempt.stage = Stage::Cancelled;
                }
                self.note = Some(self.lost_note(rules));
            }
            Some(Stage::Reading) if !reserved => {
                self.drop_waiting_press();
                self.note = Some(self.lost_note(rules));
            }
            _ => {}
        }
        if self
            .opening
            .as_ref()
            .is_none_or(|opening| !rules.holds(opening))
        {
            self.clear_rows();
            self.opening = None;
            let pick = self.found.pick.as_ref().map(|(id, _)| id.as_str());
            let opened = rules.open_picked(current, window, &self.found.id, pick);
            self.opening = opened.ok();
        }
        self.needs_update = self
            .opening
            .as_ref()
            .is_some_and(|opening| rules.needs_update(current, opening));
        let Some(opening) = &self.opening else {
            return;
        };
        let free = matches!(rules.opening_phase(opening), None | Some(SlotPhase::Free));
        if !free || self.attempt.is_some() || self.note == Some(Note::Refused) {
            self.clear_rows();
            return;
        }
        let Self {
            found,
            opening,
            allow,
            decline,
            check,
            note,
            ..
        } = self;
        let Some(opening) = opening.as_ref() else {
            return;
        };
        let allows = found.whole && *note != Some(Note::Unsigned(Status::OnPhone));
        // The row a computer check waits on keeps its press until the check
        // ends: if it no longer holds, the check finds that and ends.
        let checked = check.map(|check| check.binding);
        for (decision, row) in [(Decision::Allow, allow), (Decision::Decline, decline)] {
            if decision == Decision::Allow && !allows {
                *row = None;
                continue;
            }
            if row.as_ref().is_some_and(|row| {
                Some(row.binding) != checked && !rules.intent_valid(current, &row.intent)
            }) {
                *row = None;
            }
            if row.is_none()
                && let Ok(intent) = rules.prepare(current, opening, decision)
            {
                *row = Some(Row {
                    binding: next_number(),
                    decision,
                    intent,
                });
            }
        }
    }

    /// What to say once the rules gave back the reservation of an Allow that
    /// was being signed. A card with one record says only that nothing was
    /// sent. A card with several names a change of the card itself, which
    /// also ended this review's opening; a changed key doesn't.
    fn lost_note(&self, rules: &Rules) -> Note {
        let kept = self
            .opening
            .as_ref()
            .is_some_and(|opening| rules.holds(opening));
        if self.verifies() && !kept {
            Note::Changed
        } else {
            Note::NotSent
        }
    }

    /// Whether the card has two or more things to sign.
    fn signs_list(&self) -> bool {
        let review = self.found.card.signable();
        review.is_some_and(|review| review.signs_list())
    }

    fn is_automation(&self) -> bool {
        let review = self.found.card.signable();
        review.is_some_and(|review| review.is_automation())
    }

    /// Whether an Allow is confirmed by this computer's vault rather than by
    /// this app: a card with connections alone, on its own computer.
    fn vault_asks(&self) -> bool {
        let review = self.found.card.signable();
        matches!(self.found.place, WritePlace::Here)
            && self
                .attempt
                .is_some_and(|_| review.is_some_and(|review| review.is_vaults_alone()))
    }

    /// Whether the footer speaks of the one check for all of the card. A
    /// permission card with one record keeps its own words.
    fn verifies(&self) -> bool {
        self.signs_list() || self.is_automation()
    }

    fn reads_first(&self) -> bool {
        self.attempt.is_some_and(|one| one.stage == Stage::Reading)
    }

    /// Where the answer to this review's card stands in the rules, which
    /// every window shares.
    fn phase(&self, rules: &Rules) -> Option<SlotPhase> {
        self.found
            .computer
            .as_deref()
            .and_then(|computer| rules.slot_phase(computer, &self.found.id))
    }

    /// What the review draws now. The footer follows the card's answer
    /// slot, which every window shares. A press that sent nothing is told
    /// of only while the rules still hold this review open: once the card
    /// can't be answered here (its deadline passed, or nothing proves any
    /// longer where it was filed), the footer says that instead.
    fn drawn(&self, rules: &Rules) -> Drawn {
        let phase = self.phase(rules);
        let allow = self.allow.as_ref().map(|row| row.binding);
        let decline = self.decline.as_ref().map(|row| row.binding);
        let status = match (self.note, phase) {
            (Some(Note::Refused), _) => Some(Status::Refused),
            (_, Some(SlotPhase::Reserved)) if self.reads_first() => Some(Status::Proving),
            (_, Some(SlotPhase::Reserved)) if self.verifies() => Some(Status::Verifying),
            (_, Some(SlotPhase::Reserved)) => Some(Status::Waiting),
            // This computer's vault asks the person itself.
            (_, Some(SlotPhase::Outstanding)) if self.vault_asks() => Some(Status::Verifying),
            (_, Some(SlotPhase::Outstanding)) => Some(Status::Sending),
            (_, Some(SlotPhase::Checking)) => Some(Status::Checking),
            (_, Some(SlotPhase::Unconfirmed | SlotPhase::Unfinished)) => Some(Status::Unconfirmed),
            (_, Some(SlotPhase::Settled)) => Some(Status::Settled),
            (_, None | Some(SlotPhase::Free)) if self.needs_update => Some(Status::NeedsUpdate),
            (
                Some(
                    note @ (Note::NotSent
                    | Note::VaultHeld
                    | Note::NothingApproved
                    | Note::Changed
                    | Note::VaultRefused(_)
                    | Note::Unsigned(_)),
                ),
                None | Some(SlotPhase::Free),
            ) if self.check.is_none() && self.opening.is_some() => Some(match note {
                Note::NothingApproved => Status::NothingApproved,
                Note::Changed => Status::Changed,
                Note::VaultRefused(why) => Status::VaultRefused(why),
                Note::Unsigned(why) => why,
                _ => Status::NotSent,
            }),
            (_, None | Some(SlotPhase::Free)) if self.check.is_some() => Some(Status::Waiting),
            (_, None | Some(SlotPhase::Free)) => {
                (allow.is_none() && decline.is_some()).then_some(Status::DeclineOnly)
            }
        };
        let show_setup = status.is_none() || status == Some(Status::DeclineOnly);
        Drawn {
            serial: self.found.serial,
            record: self
                .found
                .pick
                .as_ref()
                .filter(|(_, picked)| *picked)
                .map(|(id, _)| id.clone()),
            allow,
            decline,
            status,
            preparing: false,
            vault_hold: None,
            check_again: None,
            setup: if show_setup {
                self.setup.drawn.clone()
            } else {
                None
            },
            setup_again: show_setup && self.setup.again,
            setup_binding: show_setup.then_some(self.setup.binding).flatten(),
            first: None,
        }
    }

    /// Adds what the review says of a first Allow: the step of the one that
    /// runs here (`step`), or why the last one here sent nothing (`reason`),
    /// and otherwise, while the setup is `offered` as Allow, what its press
    /// will ask. While one runs, nothing else the footer holds is drawn.
    fn with_first(
        mut drawn: Drawn,
        step: Option<Step>,
        reason: Option<&str>,
        offered: bool,
        phase: Option<SlotPhase>,
    ) -> Drawn {
        let sending = phase == Some(SlotPhase::Outstanding);
        if let Some(step) = step {
            let step = if sending {
                Step::Sending(Status::Sending.words())
            } else {
                step
            };
            return Drawn {
                allow: None,
                decline: None,
                status: None,
                check_again: None,
                setup: None,
                setup_binding: None,
                first: Some(First::Running(step)),
                ..drawn
            };
        }
        let offer = offered
            && matches!(&drawn.setup, Some(Setup::Offer(offer))
                if offer.0.action() == GrantSetupAction::Local);
        drawn.first = if offer {
            Some(First::Offered(reason.unwrap_or(TWICE).to_owned()))
        } else {
            reason
                .filter(|_| {
                    matches!(
                        drawn.status,
                        None | Some(Status::NotSent | Status::DeclineOnly | Status::Proving)
                    )
                })
                .map(|reason| First::Over(reason.to_owned()))
        };
        if matches!(drawn.first, Some(First::Over(_))) && drawn.status == Some(Status::NotSent) {
            // The reason says it in this review's own words.
            drawn.status = None;
            drawn.vault_hold = None;
        }
        drawn
    }

    /// Whether `window` still shows exactly the review this was found in.
    fn shown_in(&self, s: &App, window: &WindowState) -> bool {
        probe(s, window).is_some_and(|now| now.is(&self.found))
    }
}

/// Ends each held review its window no longer shows exactly as found, and
/// starts holding each review a window newly shows. Whether anything
/// changed.
fn reconcile(s: &mut App) -> bool {
    enum Verdict {
        Keep,
        Drop,
        Replace(Box<Found>),
    }
    let held = &s.data.approval_keys.grant.held;
    let mut verdicts: Vec<(u64, Verdict)> = held
        .keys()
        .filter(|&&number| s.windows.numbered_id(number).is_none())
        .map(|&number| (number, Verdict::Drop))
        .collect();
    for (number, window) in s.windows.numbered() {
        let verdict = match (held.get(&number), probe(s, window)) {
            (Some(held), Some(now)) if now.is(&held.found) => Verdict::Keep,
            (_, Some(now)) => Verdict::Replace(Box::new(now.owned())),
            (Some(_), None) => Verdict::Drop,
            (None, None) => continue,
        };
        verdicts.push((number, verdict));
    }
    let driver = &mut s.data.approval_keys.grant;
    let mut changed = false;
    for (number, verdict) in verdicts {
        match verdict {
            Verdict::Keep => {}
            Verdict::Drop => {
                // Dropping the opening retires it in the rules, which stops
                // an answer this review started and hasn't sent yet.
                driver.held.remove(&number);
                changed = true;
            }
            Verdict::Replace(found) => {
                driver.held.insert(number, Held::new(*found));
                changed = true;
            }
        }
    }
    changed
}

/// Ends the wait of each review whose computer check ended without its
/// press being admitted: declined, unavailable, out of time, ended by a
/// change, or overtaken by another press. Nothing was sent for it. Its row
/// is let go, and the next refresh prepares a new one under a new binding,
/// for a fresh press only. A setup control drawn before the check gets a new
/// binding in the same way. Whether any wait ended.
fn end_checks(s: &mut App) -> bool {
    let checks = &s.screen_reader;
    let mut ended = false;
    for held in s.data.approval_keys.grant.held.values_mut() {
        let Some(check) = held.check else {
            continue;
        };
        if checks.waiting(check.serial) {
            continue;
        }
        alfonso_core::log_line!("approval key: the check for a press ended without a yes");
        held.check = None;
        held.take_row(check.binding);
        held.setup.binding = None;
        if held.note != Some(Note::Refused) {
            held.note = Some(if check.setup {
                Note::BackedOut
            } else {
                Note::NotSent
            });
        }
        ended = true;
    }
    ended
}

fn seen(s: &App, now: i64) -> Seen {
    let data = &s.data;
    let zone = s.zone();
    let offset = DateTime::from_timestamp_millis(now).map_or(0, |at| {
        zone.offset_from_utc_datetime(&at.naive_utc())
            .fix()
            .local_minus_utc()
    });
    Seen {
        approvals: Shown::version(&data.approvals),
        keys: *Shown::peek(&data.approval_keys.cells.seen),
        computers: Shown::version(&data.computers),
        bindings: Shown::version(&data.computer_bindings),
        epoch: data.sign_ins_transport_epoch,
        zone: (matches!(zone, Zone::Utc), offset),
    }
}

/// The route a held card's answer goes over now: the filing computer's
/// link, or this computer's own connection.
fn route_conn(
    approvals: &alfonso_core::wire::consent::Approvals,
    routes: &dyn alfonso_core::approval_registration::LiveRoutes,
    id: &str,
) -> Option<alfonso_core::wire::conn::Conn> {
    let route = match approvals.computer_of(id) {
        Some(computer) => routes.paired(computer),
        None => routes.here(),
    }?;
    route.conn().cloned()
}

impl Driver {
    /// Whether this app's answer to the card `id` was sent and nothing is known
    /// of it yet. A card that leaves its list meanwhile most likely left because
    /// of that very answer.
    pub(crate) fn answer_under_way(&self, id: &str) -> bool {
        self.recovering.keys().any(|slot| slot.1 == id)
    }

    /// Whether the reply to this app's answer to the card `id` can still come. Not
    /// once it was lost: a read of the card then says what became of it.
    pub(crate) fn reply_is_due(&self, id: &str) -> bool {
        self.recovering.keys().any(|slot| {
            let phase = self.rules.slot_phase(&slot.0, &slot.1);
            slot.1 == id && matches!(phase, Some(SlotPhase::Reserved | SlotPhase::Outstanding))
        })
    }

    /// A list that proves a card went out, which changes what its footer says.
    pub(super) fn read_started(&mut self) {
        self.due = true;
    }

    /// Only the exact review held by the last poll can ask for its initial
    /// registration read. A visit still has to corroborate its filing route.
    pub(super) fn registration_status_demand(
        &self,
        window: u64,
        serial: u64,
        id: &str,
    ) -> StatusDemand {
        self.held
            .get(&window)
            .filter(|held| held.found.serial == serial && held.found.id == id)
            .map_or(StatusDemand::Wait, |held| held.setup.status_demand)
    }

    /// The driver's step in each poll, after the grant lists have settled.
    /// `listed` says whether settling took a list reply in this poll, which
    /// changes no version a recheck could otherwise notice. The rows are
    /// worked out again only when something they depend on changed.
    pub(super) fn poll(s: &mut App, listed: bool) -> bool {
        let lifecycle = reconcile(s);
        let ended = end_checks(s);
        let now = s.app_clock_ms();
        let seen = seen(s, now);
        let driver = &mut s.data.approval_keys.grant;
        // The timer sleeps on the computer's steady clock, and the app's
        // clock can pass the timer's moment first: across the computer
        // sleeping, or when its time is set ahead. A poll for any reason
        // from that moment on then works the rows out as the timer would
        // have, and sets the timer for the next moment ahead.
        let lapsed = driver.timer.as_ref().is_some_and(|timer| timer.at <= now);
        if !lifecycle
            && !ended
            && !listed
            && !driver.due
            && !lapsed
            && driver.staged.is_empty()
            && driver.reads.is_empty()
            && driver.seen == Some(seen)
        {
            // A smaller jump can still leave the sleep set too late. Move
            // just that wake, without rebuilding an unchanged review.
            if let Some(timer) = &driver.timer
                && !timer.holds(timer.at, now)
                && let Some(live) = Shown::peek(&s.live).as_ref()
            {
                driver.timer = Some(Timer::start(live, timer.at, now));
            }
            return false;
        }
        driver.due = false;
        driver.seen = Some(seen);
        #[cfg(test)]
        {
            driver.projections += 1;
        }
        // Report the change in the frame that receives it. An idle window
        // might have no further reason to poll after the reply.
        let before = Shown::version(&s.data.approval_keys.cells.grant);
        let mut answered = work(s, now);
        let keys = &mut s.data.approval_keys;
        if std::mem::take(&mut keys.grant.key_gone) {
            // Worked out again at once: no frame may offer Allow with a key
            // that is gone.
            keys.registration_changed(|rules| rules.vault_key_gone());
            read_here_again(s);
            answered.extend(work(s, now));
            s.wake_for_poll();
        }
        for window in answered {
            if let Some(window) = s.windows.numbered_id(window)
                && let Some(crate::dialog::Dialog::Ask(opened)) = &*s.windows.get(window).dialog
            {
                let id = opened.id.clone();
                crate::panes::ask_dialog::answered_close(s, window, &id);
            }
        }
        Shown::version(&s.data.approval_keys.cells.grant) != before
    }
}

/// Reads this computer's own registration as Check again on a review does,
/// over the connection a review's answer goes by.
fn read_here_again(s: &mut App) {
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let data = &s.data;
    let device = data.approval_keys.current_device();
    let route = live
        .routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        )
        .here();
    if let Some(route) = route {
        live.read_review_status(&mut s.data, &route, None, true);
    }
}

/// Rechecks the rules with the live owners, acts on each kept completion,
/// follows each answer that may have arrived, refreshes every held review's
/// rows and what each draws, and sets the timer. Returns the windows whose
/// review this computer answered, whose dialogs close.
fn work(s: &mut App, now: i64) -> Vec<u64> {
    use crate::source::screen_reader::feedback;
    let zone = s.zone();
    let clock = s.app_clock_reader();
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return Vec::new();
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
    // Computer names and this app's fingerprint for held-vault notes, read
    // before `data.approval_keys` is borrowed mutably below. Every held review
    // is included, since this poll's completions may add a note of this kind.
    let held_vault_inputs: BTreeMap<u64, (String, Option<String>)> = data
        .approval_keys
        .grant
        .held
        .iter()
        .filter_map(|(&window, held)| {
            let computer = held.found.computer.clone().or_else(|| {
                data.approvals
                    .computer_of(&held.found.id)
                    .map(str::to_owned)
            })?;
            let other = data.approval_computer_name(&computer);
            let app = data.approval_keys.view(&computer).app;
            Some((window, (other, app)))
        })
        .collect();
    let keys = &mut data.approval_keys;
    let current = Current {
        approvals: &data.approvals,
        registration: &keys.registration,
        routes: &routes,
        zone: &zone,
        now_ms: now,
    };
    let mut setup_challenges: BTreeMap<_, _> = keys
        .grant
        .held
        .iter()
        .filter_map(|(&window, held)| {
            let which = s.windows.numbered_id(window)?;
            let challenge = super::owner::grant_setup::challenge(
                keys,
                &current,
                which,
                held.found.serial,
                &held.found.id,
                &held.found.place,
            )?;
            Some((window, challenge))
        })
        .collect();
    let looking_for_key = keys.key_lookup_pending();
    let paired_card_reads: BTreeSet<_> = keys
        .computers
        .keys()
        .filter(|computer| keys.card_read_out(computer))
        .map(String::as_str)
        .collect();
    let driver = &mut keys.grant;
    recover::take_back(driver, &current);
    // Reviews whose windows changed were ended above, so a completion for
    // one of them finds no review to act on, and a signature for one of
    // them is dropped unsent.
    driver.rules.recheck(&current);
    let mut accepted = Vec::new();
    let mut answered = Vec::new();
    let mut left_first = Vec::new();
    let mut speech = Vec::new();
    let mut queue: std::collections::VecDeque<Staged> = std::mem::take(&mut driver.staged).into();
    while let Some(staged) = queue.pop_front() {
        if matches!(
            staged.completion,
            Completion::Answered(..) | Completion::Dropped
        ) && let Some(said) = driver.submitted.remove(&staged.attempt)
        {
            let words = match &staged.completion {
                Completion::Answered(AnswerOutcome::Accepted, _) => feedback::answered(&said.label),
                Completion::Answered(AnswerOutcome::NotSent | AnswerOutcome::VaultHeld, _) => {
                    Status::NotSent.words().to_owned()
                }
                Completion::Answered(AnswerOutcome::Refused, _) => {
                    Status::Refused.words().to_owned()
                }
                Completion::Answered(AnswerOutcome::VaultRefused(why), _) => (*why).to_owned(),
                _ => feedback::ANSWER_UNKNOWN.to_owned(),
            };
            speech.push((said.window, words));
        }
        // The list outlives the review. An accepted answer can reach us
        // without a watch event, even after the person closed the dialog.
        let confirmed = if let Completion::Answered(AnswerOutcome::Accepted, filing) =
            &staged.completion
            && let Some(id) = filing.pending_id(&current)
        {
            answered.push(id.to_owned());
            true
        } else {
            // Approvals tells its lists before it replies, so the card can be
            // gone from here by the time its own answer is taken.
            if let Completion::Answered(AnswerOutcome::Accepted, filing) = &staged.completion
                && !current.approvals.cards.contains_key(filing.id())
            {
                left_first.push(filing.id().to_owned());
            }
            false
        };
        let Some((&window, held)) = driver
            .held
            .iter_mut()
            .find(|(_, held)| held.attempt.is_some_and(|a| a.id == staged.attempt))
        else {
            continue;
        };
        let Some(attempt) = held.attempt.take() else {
            continue;
        };
        match (staged.completion, attempt.stage) {
            (Completion::Signed(signed), Stage::Signing) => {
                // The rules check the signature, and everything the press
                // was for, against the owners as they are now.
                match driver.rules.signing_finished(&current, signed) {
                    Ok(request) => {
                        held.attempt = Some(Attempt {
                            id: attempt.id,
                            stage: Stage::Sent,
                            decision: attempt.decision,
                        });
                        if let Some(decision) = attempt.decision {
                            let label = answer_label(&held.found.card, decision, &zone);
                            driver
                                .submitted
                                .insert(attempt.id, AnswerSpeech::new(window, label, now));
                        }
                        recover::follow(
                            &mut driver.recovering,
                            &held.found,
                            attempt.id,
                            attempt.decision,
                        );
                        let sent = send(
                            live,
                            &mut driver.rules,
                            &current,
                            &clock,
                            &held.found.id,
                            request,
                            attempt.id,
                        );
                        if let Some(completion) = sent {
                            queue.push_back(Staged {
                                attempt: attempt.id,
                                completion,
                            });
                        }
                    }
                    // The next read says what this computer can do now.
                    Err(Refusal::Signing(SignError::KeyGone)) => driver.key_gone = true,
                    Err(Refusal::Signing(
                        why @ (SignError::Unavailable
                        | SignError::NoPassword
                        | SignError::NotSignable),
                    )) => {
                        held.note = Some(Note::Unsigned(match why {
                            SignError::NoPassword => Status::NoPassword,
                            SignError::NotSignable => Status::OnPhone,
                            _ => Status::CantConfirm,
                        }));
                    }
                    Err(Refusal::Signing(_)) if held.verifies() => {
                        held.note = Some(Note::NothingApproved);
                    }
                    Err(Refusal::Unavailable) => {
                        alfonso_core::log_line!(
                            "approval key: the request or the key changed before it was signed"
                        );
                        held.note = Some(held.lost_note(&driver.rules));
                    }
                    Err(refusal) => {
                        alfonso_core::log_line!(
                            "approval key: an answer isn't signed: {refusal:?}"
                        );
                        let which = s.windows.numbered_id(window);
                        let serial = held.found.serial;
                        match which.filter(|&which| keys.first.answers_grant(which, serial)) {
                            Some(which) if refusal == Refusal::Signing(SignError::Cancelled) => {
                                keys.first.declined_grant(which, serial);
                            }
                            _ => held.note = Some(Note::NotSent),
                        }
                    }
                }
            }
            // A signature that comes after its attempt was cancelled, or a
            // signing task that ended without one: nothing was sent.
            (Completion::Signed(_) | Completion::Dropped, Stage::Signing | Stage::Cancelled) => {
                alfonso_core::log_line!("approval key: signing ended without a signature");
                held.note.get_or_insert(Note::NotSent);
            }
            (Completion::Answered(AnswerOutcome::Accepted, _), _) => {
                if confirmed {
                    accepted.push(window);
                }
            }
            (Completion::Answered(AnswerOutcome::NotSent, _), _) => {
                held.note = Some(Note::NotSent);
            }
            (Completion::Answered(AnswerOutcome::Refused, _), _) => {
                held.note = Some(Note::Refused);
            }
            (Completion::Answered(AnswerOutcome::VaultRefused(why), _), _) => {
                held.note = Some(Note::VaultRefused(why));
            }
            (Completion::Answered(AnswerOutcome::VaultHeld, _), _) => {
                held.note = Some(Note::VaultHeld);
            }
            // The card's slot says what became of an answer that may have
            // arrived.
            (Completion::Answered(AnswerOutcome::Unknown, _), _) => {}
            (Completion::Dropped, _) => {}
            // A signature only ever comes for an attempt still signing.
            (Completion::Signed(_), Stage::Reading | Stage::Sent) => {}
        }
    }
    for (number, window) in s.windows.numbered() {
        let shows = matches!(&*window.dialog, Some(crate::dialog::Dialog::Ask(opened))
            if !opened.read_only() && left_first.contains(&opened.id));
        if shows && !accepted.contains(&number) {
            accepted.push(number);
        }
    }
    for window in &accepted {
        driver.held.remove(window);
    }
    // Answers that may have arrived, whether or not a window still shows
    // their card: a card read that came back can change the card shown.
    Shown::apply(&mut data.approvals, |approvals| {
        for id in &answered {
            approvals.forget(id);
        }
        let mut owners = StatusContext {
            approvals,
            registration: &keys.registration,
            routes: &routes,
            zone: &zone,
        };
        let reread = reread::settle(driver, live, &mut owners, now);
        recover::reads(driver, live, &mut owners, now, declarations)
            || reread
            || !answered.is_empty()
    });
    let current = Current {
        approvals: &data.approvals,
        registration: &keys.registration,
        routes: &routes,
        zone: &zone,
        now_ms: now,
    };
    let local_card_reading = keys
        .local_card_read
        .as_ref()
        .is_some_and(|ticket| keys.registration.local_read_out(ticket));
    for (&window, held) in &mut driver.held {
        held.refresh(&mut driver.rules, &current, window);
        // An answer from before the start may stand for this card, which only
        // the registered key can tell. While that is being read, neither
        // answer is offered.
        let reading = looking_for_key
            || match current.approvals.computer_of(&held.found.id) {
                Some(computer) => paired_card_reads.contains(computer),
                None => local_card_reading,
            };
        if reading && driver.rules.waits_for_key(&current, &held.found.id) {
            held.clear_rows();
        }
        let backed_out = held.note == Some(Note::BackedOut);
        if backed_out {
            held.note = None;
        }
        let mut setup = setup::Readiness::of(
            held,
            &driver.rules,
            &current,
            local_card_reading,
            driver.key_half_made,
        );
        if backed_out && setup.drawn.is_none() {
            held.note = Some(Note::NotSent);
            setup = setup::Readiness::default();
        }
        if matches!(setup.drawn, Some(Setup::SettingUp))
            && matches!(held.phase(&driver.rules), None | Some(SlotPhase::Free))
            && let Some(challenge) = setup_challenges.remove(&window)
        {
            setup.drawn = Some(challenge);
            setup.status_demand = StatusDemand::Done;
        }
        if setup.drawn.as_ref().is_some_and(Setup::has_controls) {
            setup.binding = if setup.drawn == held.setup.drawn {
                held.setup.binding
            } else {
                None
            }
            .or_else(|| Some(next_number()));
        }
        held.setup = setup;
    }
    let mut owners = StatusContext {
        // Starting a read changes no card.
        approvals: Shown::quiet(&mut data.approvals),
        registration: &keys.registration,
        routes: &routes,
        zone: &zone,
    };
    reread::begin(driver, live, &mut owners, now, declarations);
    recover::offer(driver);
    let drawn: BTreeMap<u64, Drawn> = {
        let driver = &*driver;
        driver
            .held
            .iter()
            .map(|(&window, held)| {
                let mut drawn = held.drawn(&driver.rules);
                // A card of this computer waits for the inventory to name
                // this computer, and any card for its list to be read again.
                let computer = data.approvals.computer_of(&held.found.id);
                let proving = held.found.computer.is_none()
                    || keys.grant_lists.contains_key(&computer.map(str::to_owned));
                drawn.preparing = held.reading.is_some()
                    || proving
                    || looking_for_key
                    || match computer {
                        Some(computer) => paired_card_reads.contains(computer),
                        None => local_card_reading,
                    };
                if held.opening.is_none() && drawn.status.is_none() && proving {
                    drawn.status = Some(Status::Proving);
                }
                let drawn = recover::dressed(drawn, window, held, driver);
                let drawn = match s.windows.numbered_id(window) {
                    Some(which) => {
                        let serial = held.found.serial;
                        let surface = super::owner::Surface::Grant {
                            serial,
                            id: held.found.id.clone(),
                        };
                        Held::with_first(
                            drawn,
                            keys.first.step(&keys.registration, which, &surface, serial),
                            keys.first.reason(which, serial),
                            keys.first.offered(keys.look_only),
                            held.phase(&driver.rules),
                        )
                    }
                    None => drawn,
                };
                let mut drawn = drawn;
                if held.note == Some(Note::VaultHeld)
                    && drawn.status == Some(Status::NotSent)
                    && let Some((other, app)) = held_vault_inputs.get(&window)
                {
                    drawn.vault_hold =
                        Some(alfonso_core::panes::approval_key::held_back_try_again(
                            other,
                            app.as_deref(),
                        ));
                }
                (window, drawn)
            })
            .collect()
    };
    Shown::apply(&mut keys.cells.grant, |held| {
        let changed = *held != drawn;
        if changed {
            *held = drawn;
        }
        changed
    });
    let mut next = driver.rules.next_boundary(&data.approvals, now);
    driver.submitted.retain(|_, said| {
        if s.windows.numbered_id(said.window).is_none() {
            return false;
        }
        if let Some(at) = said.waiting_at {
            if at <= now {
                speech.push((said.window, feedback::ANSWER_WAITING.to_owned()));
                said.waiting_at = None;
            } else {
                next = Some(next.map_or(at, |boundary| boundary.min(at)));
            }
        }
        true
    });
    match next {
        None => driver.timer = None,
        Some(at)
            if driver
                .timer
                .as_ref()
                .is_some_and(|timer| timer.holds(at, now)) => {}
        Some(at) => driver.timer = Some(Timer::start(live, at, now)),
    }
    for (number, words) in speech {
        if let Some(window) = s.windows.numbered_id(number) {
            feedback::queue(s, window, words);
        }
    }
    accepted
}

/// How far past the moment its sleep should end a running timer may wake
/// the app and still be kept.
const TIMER_SLACK: Duration = Duration::from_millis(50);

impl Timer {
    /// Wakes the app once at `at`, on the app's clock, for a recheck. The
    /// sleep runs on the connection's runtime and ends with the timer.
    fn start(live: &Live, at: i64, now: i64) -> Self {
        let out = live.out.clone();
        let wait = Self::wait(at, now);
        let task = live.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            out.change_at(move |data, _| {
                let driver = &mut data.approval_keys.grant;
                driver.due = true;
                // A timer that fired is forgotten, so the next poll sets
                // another if its moment is still ahead on the app's clock.
                if driver.timer.as_ref().is_some_and(|timer| timer.at == at) {
                    driver.timer = None;
                }
            });
        });
        Self {
            at,
            wakes: Instant::now() + wait,
            task: task.abort_handle(),
        }
    }

    /// How long to sleep from the app's clock reading `now` until just past
    /// `at`.
    fn wait(at: i64, now: i64) -> Duration {
        Duration::from_millis(u64::try_from(at.saturating_sub(now)).unwrap_or(0))
            + Duration::from_millis(1)
    }

    /// Whether this timer still wakes the app for `at` in time, with the
    /// app's clock reading `now`. The app's clock can run ahead of the
    /// sleep, as it does across the computer sleeping, and a timer started
    /// before that would wake the app late.
    fn holds(&self, at: i64, now: i64) -> bool {
        self.at == at && self.wakes <= Instant::now() + Self::wait(at, now) + TIMER_SLACK
    }
}

impl ApprovalKeys {
    /// Keeps each permission answer that asks a vault first in `under_way`,
    /// and brings back the ones from before the start.
    pub(crate) fn keep_grants_in(
        &mut self,
        under_way: alfonso_core::approvals_under_way::UnderWay,
    ) {
        self.grant.rules.keep_in(under_way);
    }

    /// What the permission review in the window numbered `window` draws for
    /// answering, if that is the review of the dialog opening `serial`.
    pub(crate) fn grant_drawn(&self, window: u64, serial: u64) -> Option<&Drawn> {
        self.cells
            .grant
            .get(&window)
            .filter(|drawn| drawn.serial == serial)
    }

    /// A duration change can be drawn before the driver has prepared that
    /// record. The previous duration's binding must not stand in for it.
    pub(crate) fn grant_record_drawn(
        &self,
        window: u64,
        serial: u64,
        record: &str,
    ) -> Option<&Drawn> {
        self.grant_drawn(window, serial)
            .filter(|drawn| drawn.record.as_deref() == Some(record))
    }

    /// A picture's stand-in for what the driver would offer. No press can act on
    /// it: the driver holds no review it belongs to.
    pub(crate) fn scene_grant(&mut self, window: u64, drawn: Drawn) {
        Shown::apply(&mut self.cells.grant, |held| {
            held.insert(window, drawn);
            true
        });
    }

    /// When the rules' timer is due, for a test.
    #[cfg(test)]
    pub(crate) fn grant_timer(&self) -> Option<i64> {
        self.grant.timer.as_ref().map(|timer| timer.at)
    }

    #[cfg(test)]
    pub(crate) fn grant_sleep(&self) -> Option<tokio::task::Id> {
        self.grant.timer.as_ref().map(|timer| timer.task.id())
    }

    #[cfg(test)]
    pub(crate) fn grant_signature_arrived(&self) -> bool {
        self.grant
            .staged
            .iter()
            .any(|entry| matches!(entry.completion, Completion::Signed(_)))
    }

    /// Where the answer slot of the card `id` filed by `computer` stands in
    /// the rules.
    pub(crate) fn grant_phase(&self, computer: &str, id: &str) -> Option<SlotPhase> {
        self.grant.rules.slot_phase(computer, id)
    }

    /// Whether a signed answer to the card `id` filed by `computer` is under
    /// way, uncertain or final, in any window, so nothing else may answer it.
    pub(crate) fn grant_answers(&self, computer: &str, id: &str) -> bool {
        !matches!(self.grant_phase(computer, id), None | Some(SlotPhase::Free))
    }
}

/// Runs `f` with the rules and the live owners, the zone and the app's
/// clock, as a press is handled.
fn with_current<R>(s: &App, f: impl FnOnce(&Rules, &Current<'_, Zone>) -> R) -> Option<R> {
    let live = Shown::peek(&s.live).as_ref()?;
    let data = &s.data;
    let device = data.approval_keys.current_device();
    let routes = live.routes(
        &data.sign_ins_transport_epoch,
        Shown::peek(&data.computers),
        Shown::peek(&data.computer_bindings),
        device.as_ref(),
    );
    let zone = s.zone();
    let current = Current {
        approvals: &data.approvals,
        registration: &data.approval_keys.registration,
        routes: &routes,
        zone: &zone,
        now_ms: s.app_clock_ms(),
    };
    Some(f(&data.approval_keys.grant.rules, &current))
}

/// The row `press` names, while `window` still shows exactly the review it
/// was drawn in and that review still offers it.
fn pressed_row<'a>(s: &'a App, window: WindowId, press: &GrantPress) -> Option<&'a Row> {
    let state = s.windows.find(window)?;
    if s.windows.number(window) != press.window {
        return None;
    }
    let held = s.data.approval_keys.grant.held.get(&press.window)?;
    if !held.shown_in(s, state) || held.attempt.is_some() || held.note == Some(Note::Refused) {
        return None;
    }
    [&held.allow, &held.decline]
        .into_iter()
        .flatten()
        .find(|row| row.binding == press.binding)
}

/// The gate operation of the row `press` names in `window`, while the rules
/// would still start it. None for anything else, which then does nothing.
pub(crate) fn operation(s: &App, window: WindowId, press: &GrantPress) -> Option<Operation> {
    let row = pressed_row(s, window, press)?;
    with_current(s, |rules, current| rules.intent_valid(current, &row.intent))?
        .then(|| row.intent.operation().clone())
}

/// Whether everything a press on `press` needs to reach the rules and the
/// connection is there now, so that authorizing it at the gate is always
/// followed by spending it. An Allow also needs a signer that can ask the
/// person about exactly what the review shows.
pub(crate) fn ready(s: &App, window: WindowId, press: &GrantPress, operation: &Operation) -> bool {
    if self::operation(s, window, press).as_ref() != Some(operation) {
        return false;
    }
    let Some(row) = pressed_row(s, window, press) else {
        return false;
    };
    if row.decision == Decision::Allow
        && row
            .intent
            .confirmation()
            .and_then(|facts| signer(s, press.window, facts))
            .is_none()
    {
        return false;
    }
    let Some(held) = s.data.approval_keys.grant.held.get(&press.window) else {
        return false;
    };
    with_current(s, |_, current| {
        route_conn(&s.data.approvals, current.routes, &held.found.id).is_some()
    })
    .unwrap_or(false)
}

/// Whether `press` is on the answer that allows what the review in `window`
/// asks for.
pub(crate) fn allows(s: &App, window: WindowId, press: &GrantPress) -> bool {
    pressed_row(s, window, press).is_some_and(|row| row.decision == Decision::Allow)
}

/// Authorize only the decline of the permission review still bound to the row.
pub(crate) fn authorize_decline_once(
    s: &mut App,
    window: WindowId,
    press: &GrantPress,
    decline: &alfonso_core::wire::consent::DeclineOnce,
    now: Instant,
) -> Result<(), alfonso_core::gate::Refusal> {
    use alfonso_core::gate::Refusal;
    let data = &s.data;
    let held = data
        .approval_keys
        .grant
        .held
        .get(&press.window)
        .ok_or(Refusal::NotAuthorized)?;
    let row = held
        .decline
        .as_ref()
        .filter(|row| row.binding == press.binding)
        .ok_or(Refusal::NotAuthorized)?;
    let card = data
        .approvals
        .cards
        .get(&held.found.id)
        .ok_or(Refusal::NotAuthorized)?;
    let card_now = data
        .approvals
        .clock_of(&card.id)
        .their_time(s.app_clock_ms());
    row.intent.authorize_decline_once(
        card,
        decline,
        card_now,
        &mut s.windows.get_mut(window).gate,
        now,
    )
}

/// "Allow 3 permissions": an answer and how many permissions it covers.
fn counted(action: &str, count: usize) -> String {
    let noun = if count == 1 {
        "permission"
    } else {
        "permissions"
    };
    format!("{action} {count} {noun}")
}

/// "Approve the automation daily-fetch": an answer to an automation's card, by
/// the automation's ID; none for any other card.
fn automation_named(card: &Card, action: &str) -> Option<String> {
    let review = card.signable()?.automation_review()?;
    Some(format!("{action} the automation {}", review.flow.flow_id))
}

/// What the computer check is told of an Allow on the review of card `id`
/// that also sets this computer's approvals up: the same as of any Allow.
pub(super) fn allow_summary(s: &App, id: &str) -> Option<String> {
    let card = s.data.approvals.cards.get(id)?;
    if let Some(automation) = automation_named(card, "Approve") {
        return Some(automation);
    }
    if card.offers_records() {
        // Each of its records is one permission.
        return Some(counted("Allow", 1));
    }
    let review = card.grant_review()?;
    let view =
        alfonso_core::panes::ask_dialog::approval::permission::project(Some(&**review), &s.zone())
            .ok()?;
    let keep = view.grant_label != "Allow";
    Some(counted(
        if keep { "Keep" } else { "Allow" },
        view.rows.len(),
    ))
}

/// What an assisted press on `press` in `window` asks the computer check,
/// and what the check holds it to, while the row is one a press would start
/// now. None for anything else, which then asks nothing.
///
/// The check is told only the action and how many permissions it covers.
/// A Decline gives the number only when the review can be read; for a
/// request that can't, it names no number rather than none.
pub(crate) fn checked(s: &App, window: WindowId, press: &GrantPress) -> Option<(String, Target)> {
    let operation = self::operation(s, window, press)?;
    if !ready(s, window, press, &operation) {
        return None;
    }
    let row = pressed_row(s, window, press)?;
    let held = s.data.approval_keys.grant.held.get(&press.window)?;
    let data = &s.data;
    let id = held.found.id.as_str();
    let card = data.approvals.cards.get(id)?;
    let projected = alfonso_core::panes::ask_dialog::approval::permission::project(
        card.grant_review().map(|review| &**review),
        &s.zone(),
    )
    .ok();
    let automation = |action| automation_named(card, action);
    let summary = match row.decision {
        Decision::Allow if automation("Approve").is_some() => automation("Approve")?,
        Decision::Decline if automation("Decline").is_some() => automation("Decline")?,
        Decision::Allow => {
            let count = row.intent.confirmation()?.row_count();
            let keep = projected
                .as_ref()
                .is_some_and(|view| view.grant_label != "Allow");
            counted(if keep { "Keep" } else { "Allow" }, count)
        }
        Decision::Decline => match &projected {
            Some(view) => counted("Decline", view.rows.len()),
            None => "Decline this permission request".to_owned(),
        },
    };
    let evidence = Evidence::capture(data, id, row.intent.allow_registration())?;
    // Once anything the press reviewed changed, it stays changed, even if a
    // later arrival puts it back.
    let holds = std::rc::Rc::new(std::cell::Cell::new(true));
    let current = {
        let holds = holds.clone();
        let press = *press;
        move |s: &App, window: WindowId| {
            if !holds.get() {
                return None;
            }
            self::operation(s, window, &press).filter(|now| *now == operation)
        }
    };
    let arrival = move |data: &Data, _: &Model| {
        if holds.get() && !evidence.holds(data) {
            holds.set(false);
        }
        holds.get()
    };
    Some((summary, Target::new(current, arrival)))
}

/// What an assisted press reviewed, as `Data` holds it, for a check that
/// sees each arrival from the connection without the live connections, the
/// zone or the clock.
pub(super) struct Evidence {
    id: String,
    /// The computer that filed the card, or None for this computer's own.
    computer: Option<String>,
    card: Card,
    marker: GrantVisitMarker,
    epoch: Option<u64>,
    /// The number of the filing computer's link binding, for a paired one.
    binding: Option<u64>,
    /// For an Allow only: the approval key registration it was prepared
    /// under. A Decline never depends on the key.
    registration: Option<AllowRegistration>,
}

impl Evidence {
    pub(super) fn capture(
        data: &Data,
        id: &str,
        registration: Option<AllowRegistration>,
    ) -> Option<Self> {
        let computer = data.approvals.computer_of(id).map(str::to_owned);
        Some(Self {
            card: data.approvals.cards.get(id)?.clone(),
            marker: data.approvals.grant_visit_marker(computer.as_deref(), id),
            epoch: data.sign_ins_transport_epoch,
            binding: computer.as_deref().and_then(|computer| {
                Shown::peek(&data.computer_bindings)
                    .get(computer)
                    .map(|binding| binding.number)
            }),
            registration,
            id: id.to_owned(),
            computer,
        })
    }

    pub(super) fn holds(&self, data: &Data) -> bool {
        let approvals = &data.approvals;
        let computer = self.computer.as_deref();
        approvals.cards.get(&self.id) == Some(&self.card)
            && approvals.computer_of(&self.id) == computer
            && approvals.grant_visit_marker(computer, &self.id) == self.marker
            && data.sign_ins_transport_epoch == self.epoch
            && computer.and_then(|computer| {
                Shown::peek(&data.computer_bindings)
                    .get(computer)
                    .map(|binding| binding.number)
            }) == self.binding
            && self.registration.as_ref().is_none_or(|registration| {
                registration.still_holds(&data.approval_keys.registration)
            })
    }
}

/// A computer check opened as number `serial` for `press`. The review's
/// rows stay drawn under the same bindings, and it says it waits for
/// confirmation until the check ends.
pub(crate) fn check_opened(s: &mut App, press: &GrantPress, serial: u64) {
    let driver = &mut s.data.approval_keys.grant;
    let Some(held) = driver.held.get_mut(&press.window) else {
        return;
    };
    let wait = CheckWait {
        serial,
        binding: press.binding,
        // While an earlier check waited, the review showed no setup, so
        // what that check remembered counts.
        setup: held
            .check
            .map_or(held.setup.drawn.is_some(), |before| before.setup),
    };
    // A check this review waited on before has ended, though no poll saw it
    // yet: its row is let go unless it is the one pressed again.
    if let Some(before) = held.check.replace(wait)
        && before.binding != press.binding
    {
        held.take_row(before.binding);
    }
    held.note = None;
    driver.due = true;
    s.wake_for_poll();
}

/// The computer check couldn't be asked for `press` (no connection, the
/// system can't ask, or the summary doesn't fit). Nothing was sent. The
/// row is let go and the next poll prepares a new one, for a fresh press.
pub(crate) fn check_refused(s: &mut App, press: &GrantPress) {
    let driver = &mut s.data.approval_keys.grant;
    let Some(held) = driver.held.get_mut(&press.window) else {
        return;
    };
    if held
        .check
        .is_some_and(|check| check.binding == press.binding)
    {
        return;
    }
    alfonso_core::log_line!("approval key: a press couldn't be put to the person");
    if held.take_row(press.binding).is_some() && held.note != Some(Note::Refused) {
        held.note = Some(Note::NotSent);
    }
    driver.due = true;
    s.wake_for_poll();
}

/// The signer for the Allow whose confirmation shows `facts`, on the review
/// in the window numbered `window`: the key store as it is now, asking the
/// person in the words of an automation's or a permission's approval
/// ("Approve on …", naming the computers the permissions are for). None when
/// those facts can't be put that way.
///
/// It can also reach this computer's Credential Vault, which signs instead,
/// after its own question, where it keeps the registered key.
fn signer(s: &App, window: u64, facts: &ConfirmationFacts) -> Option<store::Signer> {
    let data = &s.data;
    let keys = &data.approval_keys;
    let vault = Shown::peek(&s.live)
        .as_ref()
        .and_then(|live| live.vault_link(data));
    let filed = match &keys.grant.held.get(&window)?.found.place {
        WritePlace::Paired { fingerprint, .. } => data.approval_computer_name(fingerprint),
        _ => alfonso_core::panes::approval_key::THIS_COMPUTER.to_owned(),
    };
    store::Signer::for_card(
        keys.store.clone(),
        keys.opener.clone(),
        keys.system,
        keys.daemon.clone(),
        facts,
        &filed,
    )
    .map(|signer| signer.with_vault(vault))
}

/// Spends the authorization the gate of `window` holds for `operation`
/// through the rules, which start the pressed row's answer: a Decline is
/// sent at once, an Allow goes to be signed. Called at once after the press
/// was authorized; the next poll works the rows out again.
pub(crate) fn start(
    s: &mut App,
    window: WindowId,
    press: GrantPress,
    operation: &Operation,
    at: Instant,
) {
    spend(s, window, press, By::Gate(operation), at);
    s.wake_for_poll();
}

/// Goes on with the Allow pressed on the review in `window` before this
/// computer's approvals were set up, now that they are and the review was
/// read again after `since`. Its press was used then: `carried` stands for
/// it, and the rules check it against the Allow the review offers now.
/// Whether the ordinary signature started.
pub(super) fn start_carried(
    s: &mut App,
    window: WindowId,
    carried: Carried<Reviewed>,
    since: &GrantReadMark,
    at: Instant,
) -> bool {
    let number = s.windows.number(window);
    let allow = |s: &App| {
        let held = s.data.approval_keys.grant.held.get(&number)?;
        Some(held.allow.as_ref()?.binding)
    };
    let binding = allow(s).or_else(|| {
        // The registration was read in this very frame.
        s.data.approval_keys.grant.due = true;
        Driver::poll(s, false);
        allow(s)
    });
    let Some(binding) = binding else {
        return false;
    };
    let press = GrantPress {
        window: number,
        binding,
    };
    let operation = operation(s, window, &press);
    if !operation.is_some_and(|operation| ready(s, window, &press, &operation)) {
        return false;
    }
    spend(s, window, press, By::Carried(carried, since), at);
    s.data
        .approval_keys
        .grant
        .held
        .get(&number)
        .is_some_and(|held| held.attempt.is_some())
}

/// What allows an answer to start: the authorization the window's gate holds
/// for the operation, or the press of a first Allow, used when it was made.
enum By<'a> {
    Gate(&'a Operation),
    Carried(Carried<Reviewed>, &'a GrantReadMark),
}

fn spend(s: &mut App, window: WindowId, press: GrantPress, by: By<'_>, at: Instant) {
    let clock = s.app_clock_reader();
    let now = clock();
    let zone = s.zone();
    let driver = &mut s.data.approval_keys.grant;
    driver.due = true;
    let taken = driver.held.get_mut(&press.window).and_then(|held| {
        // The press was admitted, so no computer check waits for it now.
        held.check = None;
        held.take_row(press.binding)
    });
    let live = Shown::peek(&s.live).as_ref();
    let (Some(row), Some(live)) = (taken, live) else {
        if let By::Gate(operation) = by {
            // Never leave the authorization for a later press to find.
            let _ = s.windows.get_mut(window).gate.consume(operation, at);
        }
        return;
    };
    let signer = row
        .intent
        .confirmation()
        .and_then(|facts| signer(s, press.window, facts));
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
    let current = Current {
        approvals: &data.approvals,
        registration: &keys.registration,
        routes: &routes,
        zone: &zone,
        now_ms: now,
    };
    let driver = &mut keys.grant;
    let started = match by {
        By::Gate(_) => driver.rules.start(
            &current,
            &mut s.windows.get_mut(window).gate,
            at,
            row.intent,
        ),
        By::Carried(carried, since) => driver
            .rules
            .start_carried(&current, carried, row.intent, since, at),
    };
    if started.is_ok()
        && let Some(held) = driver.held.get(&press.window)
    {
        let id = held.found.id.clone();
        let computer = held.found.computer.clone();
        super::owner::grant_setup::retire_filing(&mut keys.owners, &id, computer.as_deref());
        // The answer owns this filing even if its route reports NotSent in
        // this call. No window can use a setup control painted before it.
        for held in driver
            .held
            .values_mut()
            .filter(|held| held.found.id == id && held.found.computer == computer)
        {
            held.setup.binding = None;
        }
    }
    let Some(held) = driver.held.get_mut(&press.window) else {
        return;
    };
    let request = match started {
        Ok(Started::Ready(request)) => request,
        Ok(Started::Sign(job)) => {
            let Some(signer) = signer else {
                alfonso_core::log_line!("approval key: the question for the check can't be put");
                // Dropping the job gives its reservation back unsigned.
                drop(job);
                held.note = Some(Note::NotSent);
                return;
            };
            let attempt = next_number();
            held.note = None;
            held.clear_rows();
            if held.signs_list() {
                let mut owners = StatusContext {
                    approvals: Shown::quiet(&mut data.approvals),
                    registration: &keys.registration,
                    routes: &routes,
                    zone: &zone,
                };
                let read = held
                    .opening
                    .as_ref()
                    .and_then(|opening| driver.rules.begin_reread(&mut owners, now, opening));
                let Some(read) = read else {
                    alfonso_core::log_line!("approval key: the card couldn't be read again");
                    // Dropping the job gives its reservation back unsigned.
                    drop(job);
                    held.note = Some(Note::NotSent);
                    return;
                };
                held.reread_due = false;
                held.reading = Some(reread::Reading {
                    number: live.read_grant_card(read, recover::Of::Review, declarations),
                    then: Some(reread::Press { job, signer }),
                });
                held.attempt = Some(Attempt {
                    id: attempt,
                    stage: Stage::Reading,
                    decision: Some(row.decision),
                });
                return;
            }
            live.sign_grant_answer(job, signer, attempt);
            held.attempt = Some(Attempt {
                id: attempt,
                stage: Stage::Signing,
                decision: Some(row.decision),
            });
            return;
        }
        // Another answer to the card is under way: its slot says so.
        Err(Refusal::Busy) => return,
        Err(refusal) => {
            alfonso_core::log_line!("approval key: an answer didn't start: {refusal:?}");
            held.note = Some(Note::NotSent);
            return;
        }
    };
    let attempt = next_number();
    held.attempt = Some(Attempt {
        id: attempt,
        stage: Stage::Sent,
        decision: Some(row.decision),
    });
    let label = answer_label(&held.found.card, row.decision, &zone);
    driver
        .submitted
        .insert(attempt, AnswerSpeech::new(press.window, label, now));
    held.note = None;
    held.clear_rows();
    recover::follow(
        &mut driver.recovering,
        &held.found,
        attempt,
        Some(row.decision),
    );
    if let Some(completion) = send(
        live,
        &mut driver.rules,
        &current,
        &clock,
        &held.found.id,
        request,
        attempt,
    ) {
        driver.staged.push(Staged {
            attempt,
            completion,
        });
    }
}

/// Sends `request` once over the route the card `id` is answered over now,
/// with the owners in `current` and the app's clock read through `clock`
/// at each step of handing it on. What became of it when that is known at
/// once; otherwise its completion comes back later under `attempt`.
fn send(
    live: &Live,
    rules: &mut Rules,
    current: &Current<'_, Zone>,
    clock: &dyn Fn() -> i64,
    id: &str,
    request: AnswerRequest,
    attempt: u64,
) -> Option<Completion> {
    let conn = route_conn(current.approvals, current.routes, id);
    let context = SendContext {
        approvals: current.approvals,
        registration: current.registration,
        routes: current.routes,
        zone: current.zone,
    };
    live.send_grant_answer(&context, rules, conn, request, attempt, clock)
}

/// The window numbered `window` became active. An Allow being signed for a
/// review in any other window of this app is cancelled: it was pressed
/// there, and the person has since turned to another window. Its signature,
/// if one still comes, is never sent, and that review says so. Focus moving
/// to the system's own prompt, or to another application, changes nothing.
pub(crate) fn window_activated(s: &mut App, window: u64) {
    let asked = |stage| matches!(stage, Stage::Reading | Stage::Signing);
    let driver = &mut s.data.approval_keys.grant;
    // The person may have been away for any length of time.
    let returned = driver
        .held
        .get_mut(&window)
        .filter(|held| held.signs_list());
    if let Some(held) = returned {
        held.reread_due = true;
        driver.due = true;
        s.wake_for_poll();
    }
    let elsewhere = s
        .data
        .approval_keys
        .grant
        .held
        .iter()
        .any(|(&number, held)| {
            number != window && held.attempt.is_some_and(|attempt| asked(attempt.stage))
        });
    if !elsewhere {
        return;
    }
    let now = s.app_clock_ms();
    let zone = s.zone();
    let live = Shown::peek(&s.live).as_ref();
    let data = &mut s.data;
    let device = data.approval_keys.current_device();
    let routes = live.map(|live| {
        live.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        )
    });
    let keys = &mut data.approval_keys;
    let current = routes.as_ref().map(|routes| Current {
        approvals: &data.approvals,
        registration: &keys.registration,
        routes,
        zone: &zone,
        now_ms: now,
    });
    let driver = &mut keys.grant;
    for (&number, held) in &mut driver.held {
        let Some(attempt) = held.attempt.as_mut() else {
            continue;
        };
        if number == window || !asked(attempt.stage) {
            continue;
        }
        if attempt.stage == Stage::Reading {
            held.drop_waiting_press();
        } else {
            attempt.stage = Stage::Cancelled;
        }
        alfonso_core::log_line!("approval key: another window became active, nothing signed");
        held.note = Some(Note::NotSent);
        // Ending the review's opening in the rules gives back the answer's
        // reservation, so the rules refuse its signature. The opening is
        // made again at the next poll, for a fresh press only.
        match (&current, held.opening.as_ref()) {
            (Some(current), Some(opening)) => driver.rules.cancel(current, opening),
            _ => held.opening = None,
        }
    }
    driver.due = true;
    s.wake_for_poll();
}

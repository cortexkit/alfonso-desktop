//! Saving the rule an email rule form reviewed, from the app's side: the
//! press on Allow sending, the checks it must still pass when its senders
//! have been read again, and the one `rules.add` it sends.
//!
//! # What the form does
//!
//! The form keeps its own state. It tells this file what it draws, and
//! asks it whether Allow sending may be pressed:
//!
//! 1. Once open, the form calls [`Data::open_email_offer`] and
//!    [`Data::choose_email_computer`], as the offer needs.
//! 2. On every change of what the form draws, never on a redraw that
//!    changes nothing, it calls [`Data::draw_email_review`] with the form and
//!    what is typed under To: a choice, the To choice or its text, a menu
//!    opening or closing, the form showing again after another dialog
//!    covered it. Each call is a new revision of the form. A press made on
//!    an earlier revision never saves anything, even when the form comes
//!    back to what it drew then.
//! 3. Allow sending is enabled only while [`Data::email_allow`] gives a
//!    token, and the button is drawn with that token. When a pointer goes
//!    down on the button, the form hands its token to
//!    [`Data::arm_email_allow`]; the press then hands the same token to
//!    [`App::press_email_allow`]. A pointer's press counts only on the
//!    revision it went down on, so a release can't press a button drawn
//!    after the pointer went down. A key's or a screen reader's press needs
//!    no arming.
//! 4. Each poll of the app calls [`App::poll_email_saves`], which takes a
//!    press whose senders read matched on to its save, once.
//! 5. [`Data::email_save_state`] says how the form's save stands: while it
//!    is [`SaveState::Resolving`] menus and text inputs take nothing, and
//!    Cancel, Close and Esc still work.
//! 6. Covering the form calls [`Data::retire_email_presses`], and closing it
//!    [`Data::forget_email_opening`].
//!
//! # What a press does
//!
//! A press authorizes, at its window's input gate and without using it, the
//! one `rules.add` the form drew ([`EmailRule::operation`]), then has the
//! senders read once more ([`App::start_email_press_read`]). Only once that
//! read leaves the rule exactly as drawn, and the press still stands, is the
//! authorization used, the computer and Fonso reserved, and the rule handed
//! on: through the handle opened to this computer's rules module before
//! Allow sending was enabled ([`route`]), or through the paired computer's
//! email route. Any other press made for the same computer and Fonso, in
//! any window, is let go then and needs pressing anew.
//!
//! A press stands while the form, its revision, its window and that
//! window's gate, the computer's connection and offers, the senders' watch
//! and the Fonso's place are all as they were at the press, and nothing
//! else holds the computer and Fonso. Until the request is handed to the
//! connection, anything that stops it standing stops the save, with nothing
//! sent: the last check is made in the window, just before the request
//! call. After that the save is the request's: it is never sent again, and
//! whatever its answer, the computer's permissions are read whole again
//! ([`Data::email_add_settled`]), unless it is known never to have left.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::email_rule::Form;
use alfonso_core::wire::conn::CancelWrite;
use alfonso_core::wire::connection_rules::email::{EmailAdded, EmailRefusal, EmailRule};
use subc_client_rs::RouteHandle;
use tokio::sync::oneshot;

use super::super::pairs::{PairTicket, PermissionsAt};
use super::press::{self, AttemptId, Matched, PressRead};
use super::{Offers, Opening, Way, computers};
use crate::source::module_catalog::PinRefusal;
use crate::source::{Data, Live, Out};
use crate::state::{App, WindowId};

pub(super) mod route;

/// The control the press is made on, as the input gate names it.
const ALLOW: &str = "email-rule-allow";

/// An enabled Allow sending as one form drew it: the form, the window it is
/// in, and the revision of everything it drew. A press hands back the token
/// the button was drawn with, and counts only while that is still the form's
/// token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AllowToken {
    opening: Opening,
    revision: u64,
}

/// How a form's save stands, for the form to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SaveState {
    /// Nothing is under way.
    Idle,
    /// A press is reading the senders again, or its rule has gone to be
    /// saved and hasn't answered.
    Resolving,
    /// The service saved exactly the reviewed rule. `current` while the
    /// form still draws exactly what was pressed: only then does it close.
    Confirmed { current: bool },
    /// The service refused the rule and saved none of it. The refusal stays
    /// until the next press.
    Refused(EmailRefusal),
    /// The rule may or may not have been saved. It is never sent again.
    Unconfirmed,
}

/// Every open form's save, and every rule on its way to be saved.
#[derive(Default)]
pub(crate) struct Saves {
    forms: HashMap<Opening, Drawn>,
    /// Each save, by its number, from the press's authorization being used
    /// until its answer or loss is taken in, even after its form closed.
    adds: BTreeMap<u64, Add>,
    /// Authorizations held for presses let go of, for the next poll to
    /// drop from their windows' gates.
    withdrawn: Vec<(WindowId, Operation)>,
    /// How many requests were handed to a connection, for tests.
    #[cfg(test)]
    handed: usize,
    /// Stands in for this computer's rules module in a test.
    #[cfg(test)]
    pub(crate) stand_in: Option<route::StandIn>,
}

/// One form as it last told this file it draws.
struct Drawn {
    revision: u64,
    /// The rule the form reviews, with the form and the To text it was
    /// drawn from; none while it reviews no rule this app may save.
    reviewed: Option<Reviewed>,
    /// The revision a pointer went down on Allow sending in.
    armed: Option<u64>,
    /// The handle to this computer's rules module, for a rule reviewed for
    /// this computer.
    handle: Option<Prepared>,
    press: Option<Pressed>,
    state: State,
}

#[derive(Clone)]
struct Reviewed {
    form: Form,
    typed: String,
    rule: EmailRule,
    /// The Fonso the rule is for, by its agent ID.
    agent: String,
}

/// A handle opened, or opening, for one form's rule.
struct Prepared {
    key: route::Key,
    operation: Operation,
    opened: Opened,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Opened {
    /// Opening, by its number.
    Opening(u64),
    Ready(RouteHandle),
    /// It didn't open over its key; a new key opens another.
    Failed,
}

#[derive(Clone, PartialEq, Eq)]
enum State {
    Idle,
    /// The save numbered `add` is on its way.
    Sending {
        add: u64,
    },
    Confirmed {
        revision: u64,
    },
    Refused {
        refusal: EmailRefusal,
        revision: u64,
        /// The domain or address the refused rule sent to; empty for
        /// anyone. A refusal of the value names it.
        recipient: String,
    },
    Unconfirmed,
}

/// A press whose senders read hasn't been taken on yet.
#[derive(Clone)]
struct Pressed {
    attempt: AttemptId,
    revision: u64,
    rule: EmailRule,
    operation: Operation,
    at: PermissionsAt,
    agent: String,
    /// For this computer, the handle's key at the press.
    key: Option<route::Key>,
}

/// One rule on its way to be saved.
struct Add {
    opening: Opening,
    revision: u64,
    matched: Matched,
    rule: EmailRule,
    ticket: Option<PairTicket>,
    via: Via,
    stage: Stage,
}

enum Via {
    Here { key: route::Key },
    Paired { cancel: Arc<CancelWrite> },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Not yet handed to the request call.
    Waiting,
    /// Handed to the request call, or, for a paired computer, to its link,
    /// which still holds it back if cancelled before it leaves.
    HandedOff,
    /// Stopped before the request call: nothing goes.
    Cancelled,
}

impl Drawn {
    fn new() -> Self {
        Self {
            revision: 0,
            reviewed: None,
            armed: None,
            handle: None,
            press: None,
            state: State::Idle,
        }
    }
}

impl Add {
    /// Whether everything the save stood on still stands: its form, at the
    /// revision pressed, with the senders, the watch, the connection, its
    /// offers and the Fonso's place as the press's read matched them, and,
    /// for this computer, the rules module's pin on the same connection.
    fn stands(&self, data: &Data) -> bool {
        let saves = &data.permission_reads.offers.saves;
        let form = saves
            .forms
            .get(&self.opening)
            .is_some_and(|drawn| drawn.revision == self.revision);
        let via = match &self.via {
            Via::Here { key } => route::key_now(data).as_ref() == Some(key),
            Via::Paired { .. } => true,
        };
        form && via && self.matched.stands(data)
    }
}

impl Offers {
    /// Lets go of the press under way in `opening`: its senders read ends,
    /// and its authorization is dropped at the next poll.
    fn end_press(&mut self, opening: Opening, why: press::Why) {
        let Some(pressed) = self
            .saves
            .forms
            .get_mut(&opening)
            .and_then(|drawn| drawn.press.take())
        else {
            return;
        };
        alfonso_core::log_line!("email rule save: a press was let go: {why:?}");
        press::retire_opening(&mut self.presses, opening, why);
        self.saves
            .withdrawn
            .push((opening.window, pressed.operation));
    }
}

/// How `machine` is saved to: this computer, or the paired computer by its
/// machine id, as the form's computer is followed now.
fn at_of(offers: &Offers, machine: &str) -> Option<PermissionsAt> {
    match offers.computers.get(machine)?.over.as_ref()? {
        Way::Here { .. } => Some(PermissionsAt::Here),
        Way::Paired(_) => Some(PermissionsAt::Paired(machine.to_owned())),
    }
}

impl Data {
    /// The form in `opening` changed what it draws: it now reviews the rule
    /// `drawn` gives, a form and what is typed under To, or none. A new
    /// revision starts, whatever was drawn before, and a press made on an
    /// earlier one no longer stands.
    pub(crate) fn draw_email_review(&mut self, opening: Opening, drawn: Option<(&Form, &str)>) {
        let offers = &mut self.permission_reads.offers;
        if !offers.openings.contains_key(&opening) {
            return;
        }
        let revision = offers.next_serial();
        let reviewed = drawn.and_then(|(form, typed)| {
            let review = form.review(typed)?;
            Some(Reviewed {
                rule: review.rule()?,
                form: form.clone(),
                typed: typed.to_owned(),
                agent: review.agent_id,
            })
        });
        let entry = offers.saves.forms.entry(opening).or_insert_with(Drawn::new);
        entry.revision = revision;
        entry.reviewed = reviewed;
        entry.armed = None;
        sweep(self);
    }

    /// The token Allow sending is drawn with in the form in `opening`, while
    /// it may be pressed: the form reviews a rule this app may save, over
    /// exactly what is offered now, on the computer it chose; that
    /// computer's senders can be relied on; no save holds that computer and
    /// Fonso; no press or save of the form is under way, and it hasn't
    /// saved, or lost, a rule; a refused rule needs a new revision; and, for
    /// this computer, the handle to its rules module is open over the pin
    /// and connection current now.
    pub(crate) fn email_allow(&self, opening: Opening) -> Option<AllowToken> {
        let offers = &self.permission_reads.offers;
        let drawn = offers.saves.forms.get(&opening)?;
        let reviewed = drawn.reviewed.as_ref()?;
        let pressable = match &drawn.state {
            State::Idle => true,
            State::Refused { revision, .. } => *revision != drawn.revision,
            State::Sending { .. } | State::Confirmed { .. } | State::Unconfirmed => false,
        };
        let machine = reviewed.rule.computer();
        if !pressable
            || drawn.press.is_some()
            || offers.openings.get(&opening)?.as_deref() != Some(machine)
            || *reviewed.form.offer() != self.email_offer()
            || !self.email_senders_usable(machine)
        {
            return None;
        }
        let at = at_of(offers, machine)?;
        if self.email_pair_reserved(&at, &reviewed.agent) {
            return None;
        }
        if at == PermissionsAt::Here && ready_handle(self, drawn, reviewed).is_none() {
            return None;
        }
        Some(AllowToken {
            opening,
            revision: drawn.revision,
        })
    }

    /// A pointer went down on Allow sending drawn with `token`. Its release
    /// presses only that token, while it is still the form's.
    pub(crate) fn arm_email_allow(&mut self, token: AllowToken) -> bool {
        if self.email_allow(token.opening) != Some(token) {
            return false;
        }
        let saves = &mut self.permission_reads.offers.saves;
        let Some(drawn) = saves.forms.get_mut(&token.opening) else {
            return false;
        };
        drawn.armed = Some(token.revision);
        true
    }

    /// How the save of the form in `opening` stands.
    pub(crate) fn email_save_state(&self, opening: Opening) -> SaveState {
        let Some(drawn) = self.permission_reads.offers.saves.forms.get(&opening) else {
            return SaveState::Idle;
        };
        if drawn.press.is_some() {
            return SaveState::Resolving;
        }
        match &drawn.state {
            State::Idle => SaveState::Idle,
            State::Sending { .. } => SaveState::Resolving,
            State::Confirmed { revision } => SaveState::Confirmed {
                current: *revision == drawn.revision,
            },
            State::Refused { refusal, .. } => SaveState::Refused(refusal.clone()),
            State::Unconfirmed => SaveState::Unconfirmed,
        }
    }

    /// The domain or address the rule refused in `opening` sent to, while
    /// the form shows that refusal; empty for anyone.
    pub(crate) fn email_refused_recipient(&self, opening: Opening) -> Option<&str> {
        let drawn = self.permission_reads.offers.saves.forms.get(&opening)?;
        match &drawn.state {
            State::Refused { recipient, .. } if drawn.press.is_none() => Some(recipient),
            _ => None,
        }
    }
}

/// The handle open for the rule `reviewed` the form `drawn` reviews for
/// this computer, while it was opened over the pin and connection current
/// now.
fn ready_handle(
    data: &Data,
    drawn: &Drawn,
    reviewed: &Reviewed,
) -> Option<(route::Key, RouteHandle)> {
    let prepared = drawn.handle.as_ref()?;
    let Opened::Ready(handle) = prepared.opened else {
        return None;
    };
    (route::key_now(data).as_ref() == Some(&prepared.key)
        && prepared.operation == reviewed.rule.operation())
    .then(|| (prepared.key.clone(), handle))
}

/// The form in `opening` closed: its press ends, and a save of it not yet
/// handed to its connection goes nowhere.
pub(super) fn forget(data: &mut Data, opening: Opening) {
    let offers = &mut data.permission_reads.offers;
    offers.end_press(opening, press::Why::Closed);
    offers.saves.forms.remove(&opening);
    sweep(data);
}

/// Another dialog covered the form in `opening`: that is a new revision of
/// it, so its press ends, and a save of it not yet handed to its connection
/// goes nowhere. The form calls [`Data::draw_email_review`] when it shows
/// again.
pub(super) fn covered(data: &mut Data, opening: Opening) {
    let offers = &mut data.permission_reads.offers;
    offers.end_press(opening, press::Why::Closed);
    let revision = offers.next_serial();
    if let Some(drawn) = offers.saves.forms.get_mut(&opening) {
        drawn.revision = revision;
        drawn.armed = None;
    }
    sweep(data);
}

/// Stops each save that no longer stands before its request leaves: one not
/// yet handed to its request call goes nowhere, and a paired computer's
/// link is told to hold back one it hasn't sent yet.
pub(super) fn sweep(data: &mut Data) {
    let ended: Vec<u64> = data
        .permission_reads
        .offers
        .saves
        .adds
        .iter()
        .filter(|(_, add)| add.stage != Stage::Cancelled && !add.stands(data))
        .map(|(serial, _)| *serial)
        .collect();
    let adds = &mut data.permission_reads.offers.saves.adds;
    for serial in ended {
        let Some(add) = adds.get_mut(&serial) else {
            continue;
        };
        match (&add.via, add.stage) {
            (_, Stage::Waiting) => {
                alfonso_core::log_line!("email rule save: stopped before it was sent");
                add.stage = Stage::Cancelled;
            }
            (Via::Paired { cancel }, Stage::HandedOff) => cancel.cancel(),
            _ => {}
        }
    }
}

/// At each poll: stops the saves that no longer stand, and opens the
/// handle each form reviewing a rule for this computer needs, over the
/// rules module's pin and the connection current now.
pub(super) fn poll(live: &Live, data: &mut Data) {
    sweep(data);
    let key = route::key_now(data);
    let here = computers(data).and_then(|computers| computers.this_computer().map(str::to_owned));
    let mut wanted = Vec::new();
    for (opening, drawn) in &mut data.permission_reads.offers.saves.forms {
        let needs = drawn
            .reviewed
            .as_ref()
            .filter(|reviewed| Some(reviewed.rule.computer()) == here.as_deref())
            .map(|reviewed| (reviewed.rule.operation(), reviewed.rule.request()));
        let Some((operation, request)) = needs else {
            drawn.handle = None;
            continue;
        };
        let held = drawn.handle.as_ref().is_some_and(|prepared| {
            Some(&prepared.key) == key.as_ref() && prepared.operation == operation
        });
        if !held {
            drawn.handle = None;
            if let Some(key) = &key {
                wanted.push((*opening, key.clone(), operation, request));
            }
        }
    }
    if wanted.is_empty() {
        return;
    }
    let Some(line) = route::Line::of(live, data) else {
        return;
    };
    for (opening, key, operation, request) in wanted {
        let offers = &mut data.permission_reads.offers;
        let number = offers.next_serial();
        let Some(drawn) = offers.saves.forms.get_mut(&opening) else {
            continue;
        };
        drawn.handle = Some(Prepared {
            key: key.clone(),
            operation,
            opened: Opened::Opening(number),
        });
        let (out, line) = (live.out.clone(), line.clone());
        live.runtime.spawn(async move {
            let opened = line.open(&key, request).await;
            out.change(move |data| handle_opened(data, opening, number, opened));
        });
    }
}

/// Takes in the open numbered `number` of the handle for the form in
/// `opening`. Only the open still wanted, over the key still current, is
/// kept; a pin the open was refused for is let go.
fn handle_opened(
    data: &mut Data,
    opening: Opening,
    number: u64,
    opened: Result<RouteHandle, Option<PinRefusal>>,
) {
    let current = route::key_now(data);
    let saves = &mut data.permission_reads.offers.saves;
    let Some(prepared) = saves
        .forms
        .get_mut(&opening)
        .and_then(|drawn| drawn.handle.as_mut())
        .filter(|prepared| prepared.opened == Opened::Opening(number))
    else {
        return;
    };
    let key = prepared.key.clone();
    match opened {
        Ok(handle) if current.as_ref() == Some(&key) => prepared.opened = Opened::Ready(handle),
        Ok(_) => prepared.opened = Opened::Failed,
        Err(refusal) => {
            prepared.opened = Opened::Failed;
            if let Some(refusal) = refusal {
                key.refused(data, refusal);
            }
        }
    }
}

impl App {
    /// The press on Allow sending drawn with `token`, which `tx` is
    /// handling, in the window the form is in. A held key's repeats press
    /// nothing. Says whether the press started ([`Self::press_email_allow_as`]).
    pub(crate) fn press_email_allow(&mut self, token: AllowToken, tx: &rune::Tx) -> bool {
        if tx.key_repeat() || self.windows.id(tx.window_key()) != Some(token.opening.window) {
            return false;
        }
        let press = self.press_kind(ALLOW, tx);
        self.press_email_allow_as(token, press, tx.press_point().is_some())
    }

    /// The press on Allow sending drawn with `token`, of the kind `press`
    /// the window's gate gave it, by a pointer when `pointer`. It counts
    /// only while `token` is still the form's, and, for a pointer, on the
    /// revision the pointer went down on. The window's gate then authorizes
    /// the drawn rule's `rules.add` without using it, and the senders are
    /// read once more. Says whether the press started.
    pub(crate) fn press_email_allow_as(
        &mut self,
        token: AllowToken,
        press: Press,
        pointer: bool,
    ) -> bool {
        let opening = token.opening;
        if self.sample() || self.live.is_none() || !self.windows.has(opening.window) {
            return false;
        }
        if self.data.email_allow(opening) != Some(token) {
            alfonso_core::log_line!(
                "email rule save: a press on an Allow sending no longer drawn did nothing"
            );
            return false;
        }
        let saves = &mut self.data.permission_reads.offers.saves;
        let Some(drawn) = saves.forms.get_mut(&opening) else {
            return false;
        };
        let armed = drawn.armed.take();
        if pointer && armed != Some(token.revision) {
            alfonso_core::log_line!("email rule save: a pointer's press began on another revision");
            return false;
        }
        let Some(reviewed) = drawn.reviewed.clone() else {
            return false;
        };
        let key = drawn.handle.as_ref().map(|prepared| prepared.key.clone());
        let operation = reviewed.rule.operation();
        if !self.authorizes_press(opening.window, ALLOW, &operation, press) {
            return false;
        }
        let Some(attempt) = self.start_email_press_read(opening, &reviewed.form, &reviewed.typed)
        else {
            self.withdraw(opening.window, &operation);
            return false;
        };
        let offers = &mut self.data.permission_reads.offers;
        let machine = reviewed.rule.computer();
        let Some(at) = at_of(offers, machine) else {
            return false;
        };
        let Some(drawn) = offers.saves.forms.get_mut(&opening) else {
            return false;
        };
        drawn.press = Some(Pressed {
            attempt,
            revision: token.revision,
            agent: reviewed.agent,
            key: (at == PermissionsAt::Here).then_some(key).flatten(),
            at,
            operation,
            rule: reviewed.rule,
        });
        drawn.state = State::Idle;
        true
    }

    /// At each poll: drops the authorizations of presses let go of, and
    /// takes each press whose senders read answered on, while it still
    /// stands, to its save. Says whether anything changed.
    pub(crate) fn poll_email_saves(&mut self) -> bool {
        let mut changed = self.drop_withdrawn();
        let pressed: Vec<Opening> = self
            .data
            .permission_reads
            .offers
            .saves
            .forms
            .iter()
            .filter(|(_, drawn)| drawn.press.is_some())
            .map(|(opening, _)| *opening)
            .collect();
        for opening in pressed {
            changed |= self.advance_press(opening);
        }
        changed |= self.drop_withdrawn();
        changed
    }

    /// Drops from each window's gate the authorization of a press let go
    /// of, unless a press still under way there authorized the same rule.
    fn drop_withdrawn(&mut self) -> bool {
        let saves = &mut self.data.permission_reads.offers.saves;
        let withdrawn = std::mem::take(&mut saves.withdrawn);
        let pressed: Vec<(WindowId, Operation)> = saves
            .forms
            .iter()
            .filter_map(|(opening, drawn)| {
                let pressed = drawn.press.as_ref()?;
                Some((opening.window, pressed.operation.clone()))
            })
            .collect();
        let changed = !withdrawn.is_empty();
        for (window, operation) in withdrawn {
            if !pressed.contains(&(window, operation.clone())) {
                self.withdraw(window, &operation);
            }
        }
        changed
    }

    /// Takes the press under way in `opening` one step on: lets it go once
    /// it no longer stands or its read ended without a match, and saves the
    /// rule once its read matched.
    fn advance_press(&mut self, opening: Opening) -> bool {
        let Some(pressed) = self
            .data
            .permission_reads
            .offers
            .saves
            .forms
            .get(&opening)
            .and_then(|drawn| drawn.press.clone())
        else {
            return false;
        };
        let offers_end = |s: &mut Self, why| {
            s.data.permission_reads.offers.end_press(opening, why);
            true
        };
        if let Err(why) = self.press_holds(opening, &pressed) {
            return offers_end(self, why);
        }
        match self.data.email_press(pressed.attempt) {
            Some(PressRead::Reading) => return false,
            Some(PressRead::Matched) => {}
            Some(PressRead::Retired) | None => return offers_end(self, press::Why::Changed),
        }
        let Some(matched) = self.data.take_email_press_match(pressed.attempt) else {
            return offers_end(self, press::Why::Changed);
        };
        if let Err(why) = self.match_holds(opening, &pressed, &matched) {
            return offers_end(self, why);
        }
        let Some(live) = self.live.as_ref() else {
            return offers_end(self, press::Why::RouteChanged);
        };
        let via = match &pressed.key {
            Some(_) if route::Line::of(live, &self.data).is_none() => {
                return offers_end(self, press::Why::RouteChanged);
            }
            Some(key) => Via::Here { key: key.clone() },
            None => Via::Paired {
                cancel: Arc::new(CancelWrite::default()),
            },
        };
        // Everything held: the authorization is used, and the request goes
        // at once, with nothing between them that could stop it.
        if !self.consumes(opening.window, &pressed.operation) {
            return offers_end(self, press::Why::Closed);
        }
        let Some(ticket) = self
            .data
            .reserve_email_pair(pressed.at.clone(), &pressed.agent)
        else {
            return offers_end(self, press::Why::Reserved);
        };
        let Some(live) = self.live.as_ref() else {
            return offers_end(self, press::Why::RouteChanged);
        };
        start_add(live, &mut self.data, opening, pressed, matched, ticket, via);
        true
    }

    /// Whether the press `pressed` in `opening` still stands while its read
    /// is out: the form at its revision, in its open window whose gate still
    /// holds the authorization, nothing else holding the computer and Fonso,
    /// and, for this computer, the handle it was made over still current.
    fn press_holds(&self, opening: Opening, pressed: &Pressed) -> Result<(), press::Why> {
        let saves = &self.data.permission_reads.offers.saves;
        let Some(drawn) = saves.forms.get(&opening) else {
            return Err(press::Why::Closed);
        };
        if drawn.revision != pressed.revision || !self.windows.has(opening.window) {
            return Err(press::Why::Closed);
        }
        let gate = &self.windows.get(opening.window).gate;
        if gate.looks_only() || !gate.authorized(&pressed.operation, crate::gate::now(self)) {
            return Err(press::Why::Closed);
        }
        if self.data.email_pair_reserved(&pressed.at, &pressed.agent) {
            return Err(press::Why::Reserved);
        }
        if let Some(key) = &pressed.key {
            let reviewed = drawn.reviewed.as_ref().ok_or(press::Why::Closed)?;
            let ready = ready_handle(&self.data, drawn, reviewed).map(|(key, _)| key);
            if ready.as_ref() != Some(key) {
                return Err(press::Why::RouteChanged);
            }
        }
        Ok(())
    }

    /// Whether the press `pressed` in `opening` may use its authorization
    /// now that its read matched: it still holds, the match is its own and
    /// for its rule, everything the match stood on stands, the form was
    /// drawn over exactly what is offered now, the senders were read over
    /// the connection the handle was opened on, and the window is still
    /// active and settled.
    fn match_holds(
        &self,
        opening: Opening,
        pressed: &Pressed,
        matched: &Matched,
    ) -> Result<(), press::Why> {
        self.press_holds(opening, pressed)?;
        if matched.attempt() != pressed.attempt
            || matched.opening() != opening
            || *matched.rule() != pressed.rule
            || matched.at() != pressed.at
            || matched.agent() != pressed.agent
        {
            return Err(press::Why::Changed);
        }
        if !matched.stands(&self.data) {
            return Err(press::Why::Changed);
        }
        let saves = &self.data.permission_reads.offers.saves;
        let drawn = saves.forms.get(&opening).ok_or(press::Why::Closed)?;
        let reviewed = drawn.reviewed.as_ref().ok_or(press::Why::Closed)?;
        if *reviewed.form.offer() != self.data.email_offer() {
            return Err(press::Why::Changed);
        }
        let over = match &pressed.key {
            Some(key) => matched.local_link() == Some(key.link()),
            None => matched.paired_route().is_some(),
        };
        if !over {
            return Err(press::Why::RouteChanged);
        }
        let gate = &self.windows.get(opening.window).gate;
        if gate
            .check_press(Press::Direct, crate::gate::now(self))
            .is_err()
        {
            return Err(press::Why::Closed);
        }
        Ok(())
    }
}

/// Starts the save of the rule `pressed` and `matched` name, whose
/// authorization was just used and whose computer and Fonso `ticket`
/// reserves. Every other press for that computer and Fonso, in any window,
/// is let go.
fn start_add(
    live: &Live,
    data: &mut Data,
    opening: Opening,
    pressed: Pressed,
    matched: Matched,
    ticket: PairTicket,
    via: Via,
) {
    let line = match &via {
        Via::Here { .. } => route::Line::of(live, data),
        Via::Paired { .. } => None,
    };
    let handle = data
        .permission_reads
        .offers
        .saves
        .forms
        .get(&opening)
        .and_then(|drawn| {
            let reviewed = drawn.reviewed.as_ref()?;
            ready_handle(data, drawn, reviewed).map(|(_, handle)| handle)
        });
    let route = matched.paired_route().cloned();
    let machine = pressed.rule.computer().to_owned();
    let cancel = match &via {
        Via::Paired { cancel } => Some(cancel.clone()),
        Via::Here { .. } => None,
    };
    let offers = &mut data.permission_reads.offers;
    let others: Vec<Opening> = offers
        .saves
        .forms
        .iter()
        .filter(|(other, drawn)| {
            **other != opening
                && drawn
                    .press
                    .as_ref()
                    .is_some_and(|other| other.at == pressed.at && other.agent == pressed.agent)
        })
        .map(|(other, _)| *other)
        .collect();
    for other in others {
        offers.end_press(other, press::Why::Reserved);
    }
    let serial = offers.next_serial();
    if let Some(drawn) = offers.saves.forms.get_mut(&opening) {
        drawn.press = None;
        drawn.state = State::Sending { add: serial };
    }
    let rule = pressed.rule.clone();
    offers.saves.adds.insert(
        serial,
        Add {
            opening,
            revision: pressed.revision,
            matched,
            rule: pressed.rule,
            ticket: Some(ticket),
            via,
            stage: Stage::Waiting,
        },
    );
    let out = live.out.clone();
    match (line, handle, route, cancel) {
        (Some(line), Some(handle), _, _) => {
            live.runtime.spawn(async move {
                line.before_handoff().await;
                if !checkpoint(&out, serial).await {
                    out.change(move |data| landed(data, serial, route::Delivery::Withheld));
                    return;
                }
                let (_, _, body) = rule.request();
                let sent = line.send(handle, body).await;
                out.change(move |data| landed(data, serial, sent));
            });
        }
        (_, _, Some(route), Some(cancel)) => {
            live.runtime.spawn(async move {
                if !checkpoint(&out, serial).await {
                    out.change(move |data| landed(data, serial, route::Delivery::Withheld));
                    return;
                }
                let reply = match route.email(&machine) {
                    Ok(email) => email.add(&rule, &cancel).await,
                    Err(error) => Err(error),
                };
                out.change(move |data| landed(data, serial, route::Delivery::Answer(reply)));
            });
        }
        _ => {
            // Checked before the authorization was used; kept so a save
            // that can't go still settles and frees its reservation.
            landed(data, serial, route::Delivery::Withheld);
        }
    }
}

/// Asks the window, just before the request call, whether the save
/// numbered `serial` may be handed on.
async fn checkpoint(out: &Out, serial: u64) -> bool {
    let (answer, answered) = oneshot::channel();
    if !out.change(move |data| {
        let _ = answer.send(handoff(data, serial));
    }) {
        return false;
    }
    answered.await.unwrap_or(false)
}

/// The last check before the save numbered `serial` is handed to its
/// request call: it goes only if nothing stopped it and everything it
/// stood on still stands. From here it may have left.
fn handoff(data: &mut Data, serial: u64) -> bool {
    let stands = data
        .permission_reads
        .offers
        .saves
        .adds
        .get(&serial)
        .is_some_and(|add| add.stands(data));
    let saves = &mut data.permission_reads.offers.saves;
    let Some(add) = saves.adds.get_mut(&serial) else {
        return false;
    };
    if add.stage != Stage::Waiting {
        return false;
    }
    if !stands {
        alfonso_core::log_line!("email rule save: stopped at its last check");
        add.stage = Stage::Cancelled;
        return false;
    }
    add.stage = Stage::HandedOff;
    #[cfg(test)]
    {
        saves.handed += 1;
    }
    true
}

/// Takes in how the save numbered `serial` went. The computer and Fonso
/// are released at once for a save known never to have left; any other end
/// holds them until the computer's permissions are read whole again. The
/// form, if still open, shows the outcome; a refusal because a reviewed
/// sign-in changed has the senders read again.
fn landed(data: &mut Data, serial: u64, sent: route::Delivery) {
    let offers = &mut data.permission_reads.offers;
    let Some(mut add) = offers.saves.adds.remove(&serial) else {
        return;
    };
    let outcome = match sent {
        route::Delivery::Withheld | route::Delivery::NotSent => EmailAdded::NotSent,
        route::Delivery::Answer(reply) => add.rule.outcome(reply),
    };
    alfonso_core::log_line!("email rule save: {}", kind(&outcome));
    if let Some(drawn) = offers.saves.forms.get_mut(&add.opening)
        && drawn.state == (State::Sending { add: serial })
    {
        drawn.state = match &outcome {
            EmailAdded::NotSent => {
                if matches!(add.via, Via::Here { .. }) {
                    // A stale handle opens anew before the next press.
                    drawn.handle = None;
                }
                State::Idle
            }
            EmailAdded::Confirmed(_) => State::Confirmed {
                revision: add.revision,
            },
            EmailAdded::Refused(refusal) => State::Refused {
                refusal: refusal.clone(),
                revision: add.revision,
                recipient: recipient_of(&add.rule),
            },
            EmailAdded::Unconfirmed => State::Unconfirmed,
        };
    }
    if outcome == EmailAdded::Refused(EmailRefusal::ScopeChanged) {
        super::read_again(offers, add.rule.computer());
    }
    if let Some(ticket) = add.ticket.take() {
        data.email_add_settled(ticket, outcome.owes_read());
    }
}

/// The domain or address `rule` sends to, as it was sent; empty for anyone.
fn recipient_of(rule: &EmailRule) -> String {
    rule.params()["email"]["recipients"]["value"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// How the log names an outcome: never the rule, its accounts or its IDs.
fn kind(outcome: &EmailAdded) -> &'static str {
    match outcome {
        EmailAdded::Confirmed(_) => "confirmed",
        EmailAdded::Refused(_) => "refused",
        EmailAdded::NotSent => "never sent",
        EmailAdded::Unconfirmed => "not confirmed",
    }
}

#[cfg(test)]
impl Saves {
    /// How many requests were handed to a connection.
    pub(crate) fn handed(&self) -> usize {
        self.handed
    }

    /// How many saves haven't been answered or stopped yet.
    pub(crate) fn outstanding(&self) -> usize {
        self.adds.len()
    }
}

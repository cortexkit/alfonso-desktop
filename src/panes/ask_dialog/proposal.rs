//! A head's proposal to hire or retire an Alfonso, drawn as an approval card
//! in the ask's dialog: who proposes whom, where, in charge of what, and the
//! head's reason. Hire answers "Approve" with one press, Change first opens
//! the hire form filled from the proposal, Decline opens a field for an
//! optional reply to the head and the field's Decline answers "Decline", and
//! a retirement takes the same hold as Retire in a Fonso’s
//! details. Each answer goes once; Try again sends the same answer only when
//! none came back.
//!
//! A proposal may name a persona from the Catalog, whose lists the person
//! picks from on the card before Hire approves, or one the head wrote, whose
//! text Read… opens under its row. A proposal that changes the persona's own
//! choices of what the Alfonso may use names them in a Changes row.

use alfonso_core::gate::Press;
use alfonso_core::model::ago_phrase;
use alfonso_core::panes::details_dialog::Reading;
use alfonso_core::panes::hire::start::PairedPlacement;
use alfonso_core::panes::hire::{self as hire_rules, Preview, picks, proposal as rules};
use alfonso_core::wire::agent_configuration::Configuration;
use alfonso_core::wire::agent_details::{PersonaChoices, PersonaSource, Request};
use alfonso_core::wire::asks::{Pending, Refused, now_ms};
use alfonso_core::wire::hire::{
    Answer, Decision, Persona, Placement, ProposalIdentity, Proposed, Section,
};
use alfonso_core::wire::outbox;
use rune::{
    El, Key, KeyEvent, Mods, Phase, PhysicalInput, TextStyle, Tx, col, el, row, text_input,
};

use super::{Dialog, Opened};
use crate::dialog::one_holder::AskKey;
use crate::dialog::stop_everything::Input;
use crate::dialog::{
    BODY_TAB, Foot, FootAction, Frame, Ground, Head, Weight, foot_action, frame_text,
};
use crate::shown::Shown;
use crate::source::agent_dialogs::hire::{self as source, Answer as Answered, Call, Reply};
use crate::source::{
    Data,
    reach::{ChatAt, WritePlace},
};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{RADIUS_CONTROL, S4, S6, S8, S10, S12, S16};
use crate::ui::tick::{round_mark, tick_box};
use crate::ui::{MEDIUM, REGULAR, avatar};

/// The control of option `id` of the list `key` a Catalog persona offers.
pub(crate) fn pick_key(key: &str, id: &str) -> String {
    format!("proposal-pick-{key}-{id}")
}

/// Opens the reply field; the field's own Decline is [`SEND_DECLINE`].
pub(crate) const DECLINE: &str = "proposal-decline";
pub(crate) const CHANGE: &str = "proposal-change";
pub(crate) const HIRE: &str = "proposal-hire";
pub(crate) const RETRY: &str = "proposal-retry";
pub(crate) const OPEN: &str = "proposal-open";
/// The Persona row's Read…: a written persona's text, or a Catalog
/// persona in the Catalog.
pub(crate) const READ: &str = "proposal-read";
/// The Changes row's Change…, which does what Change first does.
pub(crate) const CHANGES: &str = "proposal-changes";
/// The field for an optional reply to the head that goes with a decline.
pub(crate) const REPLY: &str = "proposal-reply";
/// Leaves the reply field for the card's own presses.
pub(crate) const BACK: &str = "proposal-back";
/// Sends the decline, with the reply when one is written.
pub(crate) const SEND_DECLINE: &str = "proposal-send-decline";
/// The name the reply's words are kept under among the ask's fields, so
/// they outlast closing the dialog as an answer's words do.
pub(crate) const REPLY_FIELD: &str = "reply";
/// The retire hold shares the key of the details dialog's, since the window's
/// one hold follows the control by that key.
pub(crate) use crate::dialog::details::HOLD;

pub(in crate::panes) const REOPEN: &str = "Reopen the proposal to review it again.";
const CLOSED: &str = "This proposal is closed.";
const WAITING: &str = "Waiting for the answer…";
const UNCONFIRMED: &str =
    "The hire hasn't been confirmed. Check the list of Fonsos before trying again.";
/// Said instead of [`UNCONFIRMED`] after a decline, and after either answer to
/// a proposed retirement: neither is a hire.
const ANSWER_UNCONFIRMED: &str =
    "Your answer hasn't been confirmed. Check the list of Fonsos before trying again.";
const READING: &str = alfonso_core::panes::room::READING;
/// What a paired proposal's card and its changed form call the computer that
/// filed the proposal while the computer list gives no name for it.
const PAIRED_COMPUTER: &str = "Paired computer";

/// A review belongs to one opening, not to whichever Alfonso or connection
/// happens to be selected by the time the person presses a control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Review {
    pub(crate) key: AskKey,
    pub(crate) at: ChatAt,
    pub(crate) opening: String,
    pub(crate) decision: ProposalIdentity,
    asker: String,
    agent: String,
}

fn placed_agent(row: &Pending) -> &str {
    // Show a worker's proposal under its head when the list names both.
    row.head_agent
        .as_deref()
        .or(row.asker_agent.as_deref())
        .unwrap_or_default()
}

impl Review {
    pub(crate) fn link_current(&self, data: &Data) -> bool {
        match &self.at.place {
            WritePlace::Here => true,
            WritePlace::Waiting(_) => false,
            WritePlace::Paired {
                fingerprint,
                number,
            } => data.computer_bindings.is_current(fingerprint, *number),
        }
    }

    fn matches(&self, row: &Pending) -> bool {
        placed_agent(row) == self.agent
            && ProposalIdentity::of(row).as_ref() == Some(&self.decision)
    }

    pub(crate) fn stale(&self, data: &Data, stage: &rules::Stage) -> Option<&'static str> {
        if !self.link_current(data)
            || !data.asks.known_on(self.key.issuer.as_deref())
            || !data.proposal_operations.listed_on(&self.at.place)
        {
            return Some(REOPEN);
        }
        if matches!(stage, rules::Stage::Retired(_)) {
            return Some(CLOSED);
        }
        let Some(row) = data
            .asks
            .listed_on(self.key.issuer.as_deref(), &self.key.id)
        else {
            // If no computer lists the proposal, it was withdrawn. A proposal
            // with the same id on another computer needs its own review.
            return Some(if data.asks.computer_of(&self.key.id).is_some() {
                REOPEN
            } else {
                CLOSED
            });
        };
        if !self.matches(row) || matches!(stage, rules::Stage::Revised(_)) {
            return Some(REOPEN);
        }
        None
    }

    /// Whether `other` reviewed the same proposal, unchanged, in whichever
    /// opening and over whichever connection.
    fn same_proposal(&self, other: &Self) -> bool {
        self.key == other.key
            && self.decision == other.decision
            && self.asker == other.asker
            && self.agent == other.agent
    }

    fn draft_key(&self, row: &Pending) -> String {
        let mut parts = serde_json::json!([
            self.key.issuer,
            self.key.id,
            self.agent,
            row.asker_agent,
            row.revision,
            self.decision.hire_decision(),
        ]);
        parts.sort_all_objects();
        let digest = alfonso_core::wire::upload::sha256(parts.to_string().as_bytes());
        format!("proposal-reply:{digest}")
    }
}

/// Writes awaiting a receipt or still barred from a second dispatch. Nothing
/// in this table is owned by a window, so closing the card isn't a receipt.
#[derive(Default)]
pub(crate) struct Operations {
    sent: std::collections::HashMap<AskKey, Dispatched>,
    listed: std::collections::HashMap<String, u64>,
}

struct Dispatched {
    review: Review,
    request: Request,
    flight: Flight,
    uncertain: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flight {
    Sending,
    Unconfirmed,
    Settled,
}

impl Dispatched {
    fn words(&self) -> &'static str {
        match self.flight {
            Flight::Sending => WAITING,
            Flight::Unconfirmed if self.hires() => UNCONFIRMED,
            Flight::Unconfirmed => ANSWER_UNCONFIRMED,
            Flight::Settled => CLOSED,
        }
    }

    fn hires(&self) -> bool {
        let decision = alfonso_core::wire::hire::decision(self.review.decision.hire_decision());
        !matches!(decision, Some(Decision::Retire { .. })) && self.answer() != Some(Answer::Decline)
    }

    /// The answer a card gave; none for a hire the person changed first,
    /// which goes as a hire of its own.
    fn answer(&self) -> Option<Answer> {
        let given = self.request.params()["answer"].as_str()?;
        [Answer::Approve, Answer::Decline]
            .into_iter()
            .find(|answer| answer.label() == given)
    }

    fn retries(&self, review: &Review, request: &Request) -> bool {
        self.review == *review && self.flight == Flight::Unconfirmed && self.request == *request
    }
}

impl Operations {
    pub(crate) fn may_send(&self, review: &Review, request: &Request) -> bool {
        self.sent
            .get(&review.key)
            .is_none_or(|sent| sent.retries(review, request))
    }

    /// Hands the unconfirmed answer kept for the proposal of `review` on to
    /// that review's opening, which alone may send it again from then on. None
    /// while the answer is on its way or once it is settled, for a proposal
    /// that changed since, and for a hire the person had changed: the card
    /// doesn't show what such a hire asks for.
    fn hand_on(&mut self, review: &Review) -> Option<(Answer, Request)> {
        if !self.hands_on(review) {
            return None;
        }
        let sent = self.sent.get_mut(&review.key)?;
        let answer = sent.answer()?;
        sent.review = review.clone();
        Some((answer, sent.request.clone()))
    }

    fn hands_on(&self, review: &Review) -> bool {
        self.sent.get(&review.key).is_some_and(|sent| {
            sent.flight == Flight::Unconfirmed
                && sent.review.same_proposal(review)
                && sent.answer().is_some()
        })
    }

    pub(crate) fn start(&mut self, review: Review, request: Request) {
        let uncertain = self.sent.contains_key(&review.key);
        self.sent.insert(
            review.key.clone(),
            Dispatched {
                review,
                request,
                flight: Flight::Sending,
                uncertain,
            },
        );
    }

    fn finish_hire(
        &mut self,
        opening: &str,
        request: &Request,
        result: &Result<
            alfonso_core::wire::hire::Hired,
            alfonso_core::wire::agent_details::Failure,
        >,
    ) -> bool {
        use hire_rules::ProposalHireOutcome as Outcome;
        let Some(id) = request.params()["proposal"].as_str() else {
            return false;
        };
        // A hire that failed at a step can still start: Prefrontal carries it
        // on by itself, with no second answer.
        let started = matches!(result, Ok(alfonso_core::wire::hire::Hired::Started { .. }));
        let Some((key, sent)) = self.sent.iter_mut().find(|(key, sent)| {
            key.id == id
                && sent.review.opening == opening
                && sent.request == *request
                && (sent.flight == Flight::Sending || started && sent.flight == Flight::Unconfirmed)
        }) else {
            return false;
        };
        match Outcome::received(result, sent.uncertain) {
            Outcome::Started
            | Outcome::Abandoned
            | Outcome::Refused {
                code: "proposal_not_open" | "ask_revised",
                ..
            } => sent.flight = Flight::Settled,
            Outcome::Unconfirmed => sent.flight = Flight::Unconfirmed,
            // A press that never left bars no later one.
            Outcome::Refused { .. } | Outcome::Unsent => {
                let key = key.clone();
                self.sent.remove(&key);
            }
            Outcome::Sending => return false,
        }
        true
    }

    fn finish(&mut self, opening: &str, request: &Request, result: &Result<(), Refused>) -> bool {
        let Some((key, sent)) = self.sent.iter_mut().find(|(_, sent)| {
            sent.review.opening == opening
                && sent.request == *request
                && sent.flight == Flight::Sending
        }) else {
            return false;
        };
        match result {
            Ok(()) => sent.flight = Flight::Settled,
            Err(error) if sent.uncertain || error.maybe_sent => {
                sent.flight = Flight::Unconfirmed;
            }
            Err(error) if error.closed || error.revised => sent.flight = Flight::Settled,
            Err(_) => {
                let key = key.clone();
                self.sent.remove(&key);
            }
        }
        true
    }

    /// Whether the full list of the computer at `at` was read over that very
    /// connection.
    pub(crate) fn listed_on(&self, at: &WritePlace) -> bool {
        match at {
            WritePlace::Here => true,
            WritePlace::Waiting(_) => false,
            WritePlace::Paired {
                fingerprint,
                number,
            } => self.listed.get(fingerprint) == Some(number),
        }
    }
}

/// A full listing from the current connection is the only evidence that
/// a decision has left. A delta, lost link or in-flight request proves less.
pub(crate) fn full_listing(data: &mut Data, issuer: Option<&str>) {
    let asks = &data.asks;
    if asks.known_on(issuer) {
        let link = match issuer {
            Some(fingerprint) => {
                let Some(binding) = data.computer_bindings.get(fingerprint) else {
                    return;
                };
                Some((fingerprint, binding.number))
            }
            None => None,
        };
        Shown::apply(&mut data.proposal_operations, |operations| {
            let listed = link.is_some_and(|(fingerprint, number)| {
                if operations.listed.get(fingerprint) == Some(&number) {
                    return false;
                }
                operations.listed.insert(fingerprint.to_owned(), number);
                true
            });
            let before = operations.sent.len();
            operations.sent.retain(|key, sent| {
                key.issuer.as_deref() != issuer
                    || sent.flight == Flight::Sending
                    || asks
                        .listed_on(issuer, &key.id)
                        .is_some_and(|row| sent.review.matches(row))
            });
            listed || before != operations.sent.len()
        });
    }
}

/// Tracks transport even if the answering card no longer exists.
pub(crate) fn answer_received(data: &mut Data, reply: &Reply) -> bool {
    let mut changed = false;
    Shown::apply(&mut data.proposal_operations, |operations| {
        changed = match &reply.answer {
            Answered::Answered(request, result) => {
                operations.finish(&reply.opening, request, result)
            }
            Answered::Hired(request, result) => {
                operations.finish_hire(&reply.opening, request, result)
            }
            _ => false,
        };
        changed
    });
    changed
}

/// What the proposal card holds besides the ask: its answer and how that
/// stands.
#[derive(Default)]
pub(crate) struct State {
    /// Names the card's calls, so their replies come back to it.
    opening: String,
    card: rules::Card,
    pub(super) review: Option<Review>,
    reply_key: Option<String>,
    /// A read-only second card cannot take over when the answering card closes.
    observer: bool,
    /// The card opened while an answer from an earlier opening was kept. It
    /// sends nothing until it takes that answer over ([`take_over`]).
    waits: bool,
    /// An opening that went stale can't become writable again.
    stale: Option<&'static str>,
    /// Why the old issuing computer can no longer take this decision.
    moved: Option<String>,
    /// The issuing computer didn't find the proposal. The agent that sent it
    /// may now live on another computer.
    looking_for_issuer: bool,
    /// The name the computer list last gave the paired computer that filed
    /// the proposal, so the card still names it once the list no longer does.
    computer: Option<String>,
    control_revision: u64,
    retirement: Option<Request>,
    paired_reads: Option<Box<PairedReads>>,
    /// The fleet's identity version when the outcome was last read: a change
    /// there is when an approved hire or retirement shows.
    read_at: Option<u64>,
    /// A screen reader can't hold; its first activation readies the
    /// retirement and its second sends it.
    assistive_ready: bool,
    /// Decline was pressed: the card shows the reply field, with Back and
    /// the Decline that sends, in place of its own presses.
    replying: bool,
}

/// A card never changes its selector, so its opening and preview id identify
/// every optional reply. A newly opened card reads independently.
struct PairedReads {
    place: Reading<PairedPlacement>,
    personas: Reading<PersonaChoices>,
    preview: Option<(String, Preview)>,
}

fn preview_id(persona: &Persona) -> Option<&str> {
    match persona {
        Persona::Builtin(id) => Some(id.as_str()),
        Persona::Catalog(package) => Some(package.package.as_str()),
        Persona::Composed(_) => None,
    }
    .filter(|id| !id.trim().is_empty())
}

impl PairedReads {
    fn start(persona: &Persona) -> Self {
        Self {
            place: Reading::InFlight,
            personas: Reading::InFlight,
            preview: preview_id(persona).map(|id| (id.to_owned(), Preview::Reading)),
        }
    }

    fn finish(&mut self, proposed: &Proposed, answer: Answered) -> bool {
        match answer {
            Answered::Enumerated(result) if self.place == Reading::InFlight => {
                self.place = result.ok().zip(proposed.placement.as_ref()).map_or(
                    Reading::Failed,
                    |(list, target)| {
                        Reading::Read(PairedPlacement::from_listing(
                            &list,
                            target,
                            proposed.start_folder.as_deref(),
                        ))
                    },
                );
            }
            Answered::Personas(result) if self.personas == Reading::InFlight => {
                self.personas = result.map_or(Reading::Failed, Reading::Read);
            }
            Answered::Preview(id, result) => {
                let Some((wanted, pending @ Preview::Reading)) = self.preview.as_mut() else {
                    return false;
                };
                if *wanted != id {
                    return false;
                }
                // A preview asks by name alone. The installed version can
                // differ from the one in the proposal. Show the change ids
                // rather than borrow titles from a different persona or version.
                if let Ok(read) = &result {
                    let same = match &proposed.persona {
                        Persona::Builtin(_) => {
                            crate::dialog::hire::matches_preview(read, &id, false, None)
                        }
                        Persona::Catalog(package) => crate::dialog::hire::matches_preview(
                            read,
                            &id,
                            true,
                            package.version.as_deref(),
                        ),
                        Persona::Composed(_) => false,
                    };
                    if !same {
                        self.preview = None;
                        return true;
                    }
                }
                *pending =
                    result.map_or_else(Preview::Unread, |view| Preview::Read(Box::new(view)));
            }
            _ => return false,
        }
        true
    }
}

impl State {
    pub(super) fn new() -> Self {
        Self {
            opening: outbox::new_id(),
            ..Default::default()
        }
    }

    pub(super) fn freeze(
        &mut self,
        key: AskKey,
        at: ChatAt,
        row: &Pending,
    ) -> Option<alfonso_core::model::Ask> {
        let card = rules::Card::reviewing(row)?;
        let review = Review {
            key,
            at,
            opening: self.opening.clone(),
            asker: row.asker_agent.clone()?,
            agent: placed_agent(row).to_owned(),
            decision: card.reviewed()?.clone(),
        };
        let mut ask = row.ask.clone();
        ask.agent.clone_from(&review.agent);
        self.reply_key = Some(review.draft_key(row));
        self.card = card;
        self.review = Some(review);
        Some(ask)
    }

    /// The inventory can disappear between opening the card and the first
    /// poll. Keep the name from the same opening as the reviewed decision.
    pub(super) fn capture_caption(&mut self, s: &App) {
        if let Some(review) = &self.review
            && let Some(fingerprint) = &review.key.issuer
        {
            self.computer = s.data.computer_label(fingerprint).map(str::to_owned);
        }
    }

    pub(super) fn read_only(&mut self) {
        self.observer = true;
    }

    pub(super) fn wait_for_kept(&mut self) {
        self.waits = true;
    }
}

impl Opened {
    /// Whether the ask is a head's proposal the card can decide.
    pub(crate) fn is_proposal(&self) -> bool {
        self.closed.is_none() && self.taken.hire.is_some()
    }

    pub(crate) fn proposal_busy(&self) -> bool {
        self.proposal.card.uncertain()
            || matches!(
                self.proposal.card.stage,
                rules::Stage::Sending(..)
                    | rules::Stage::Taken(
                        Answer::Approve,
                        rules::Followed::Due | rules::Followed::Reading
                    )
            )
    }

    pub(super) fn proposal_observer(&self) -> bool {
        self.proposal.observer
    }

    pub(crate) fn proposal_reply_key(&self) -> Option<&str> {
        self.proposal.reply_key.as_deref()
    }
}

pub(super) fn guarded(s: &App, key: &AskKey) -> bool {
    Shown::peek(&s.data.proposal_operations)
        .sent
        .contains_key(key)
}

/// Has the card in the window `which`, opened while an answer from an earlier
/// opening was kept, take that answer over: once nothing came back for it,
/// and while the proposal's computer lists the proposal as the card shows it.
/// The card then offers Try again, as the one that sent the answer did.
fn take_over(s: &mut App, which: WindowId) -> bool {
    let Some(review) = opened(s, which)
        .map(|opened| &opened.proposal)
        .filter(|state| state.waits && !state.observer)
        .filter(|state| state.stale.is_none() && state.moved.is_none())
        .and_then(|state| state.review.as_ref())
        .filter(|review| review.stale(&s.data, &rules::Stage::Open).is_none())
        .cloned()
    else {
        return false;
    };
    // Looked at first, since handing it on writes.
    if !Shown::peek(&s.data.proposal_operations).hands_on(&review) {
        return false;
    }
    let Some((answer, request)) = s.data.proposal_operations.hand_on(&review) else {
        return false;
    };
    if let Some(opened) = opened_mut(s, which) {
        opened.proposal.waits = false;
        opened.proposal.card.resume(answer, request);
        opened.proposal.control_revision += 1;
    }
    true
}

pub(crate) fn proposal_opening(opened: &Opened) -> Option<&str> {
    opened
        .is_proposal()
        .then_some(opened.proposal.opening.as_str())
}

fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match s.windows.get(which).dialog.as_ref()? {
        Dialog::Ask(opened) if opened.is_proposal() => Some(opened),
        _ => None,
    }
}

fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.windows.get_mut(which).dialog.as_mut()? {
        Dialog::Ask(opened) if opened.is_proposal() => Some(opened),
        _ => None,
    }
}

fn decision(opened: &Opened) -> &Decision {
    opened
        .taken
        .hire
        .as_ref()
        .expect("a proposal carries its decision")
}

/// A proposal stays with the computer that filed it, even if its author
/// moves. A new link or a changed proposal needs a fresh review.
#[cfg(test)]
pub(crate) fn review_for_test(s: &App, which: WindowId) -> Option<Review> {
    current(s, which)?.proposal.review.clone()
}

fn current(s: &App, which: impl Which) -> Option<&Opened> {
    let opened = opened(s, which)?;
    opened.proposal.review.as_ref()?;
    blocked(s, opened).is_none().then_some(opened)
}

pub(super) fn blocked(s: &App, opened: &Opened) -> Option<&'static str> {
    let state = &opened.proposal;
    if state.moved.is_some() {
        return Some(rules::AFTER_MOVE);
    }
    let sent = opened
        .issuer_key
        .as_ref()
        .and_then(|key| s.data.proposal_operations.sent.get(key));
    if state.observer {
        return Some(sent.map_or(WAITING, Dispatched::words));
    }
    if let Some(sent) = sent.filter(|sent| sent.review.opening != state.opening) {
        return Some(sent.words());
    }
    match &state.review {
        Some(review) => review.stale(&s.data, &state.card.stage),
        // A sample has only presentation data and the input gate prevents
        // it from sending. A missing row is not a proposal made here.
        None => (!s.sample()).then_some(REOPEN),
    }
    .or(state.stale)
}

pub(super) fn paired(opened: &Opened) -> bool {
    opened
        .issuer_key
        .as_ref()
        .is_some_and(|key| key.issuer.is_some())
}

/// The line under the title of a paired proposal's card, and of its changed
/// form: the name of the computer that filed the proposal, then `rest`, the
/// line the same screen shows for a proposal made on this computer.
pub(crate) fn paired_subtitle(computer: Option<&str>, rest: &str) -> String {
    format!("{} \u{b7} {rest}", computer.unwrap_or(PAIRED_COMPUTER))
}

/// The name a paired card shows for the computer that filed it: the one the
/// computer list gives now, else the last one it gave while the card was open.
fn card_computer<'a>(s: &'a App, opened: &'a Opened, fingerprint: &str) -> Option<&'a str> {
    s.data
        .computer_label(fingerprint)
        .or(opened.proposal.computer.as_deref())
}

/// Keeps the computer list's name for the computer that filed each paired
/// card in the window, so a card keeps naming it once the list loses it, as
/// it can when that computer is disconnected.
fn remember_computers(s: &mut App, which: WindowId) -> bool {
    let named = |dialog: &Dialog| {
        let Dialog::Ask(opened) = dialog else {
            return None;
        };
        let fingerprint = opened.issuer_key.as_ref()?.issuer.as_deref()?;
        let name = s.data.computer_label(fingerprint)?;
        (opened.is_proposal() && opened.proposal.computer.as_deref() != Some(name))
            .then(|| name.to_owned())
    };
    let window = s.windows.get(which);
    let top = window.dialog.as_ref().and_then(named);
    let covered: Vec<_> = window
        .covered_dialogs
        .iter()
        .enumerate()
        .filter_map(|(i, (dialog, _))| Some((i, named(dialog)?)))
        .collect();
    if top.is_none() && covered.is_empty() {
        return false;
    }
    let window = s.windows.get_mut(which);
    if let (Some(name), Some(Dialog::Ask(opened))) = (top, window.dialog.as_mut()) {
        opened.proposal.computer = Some(name);
    }
    for (i, name) in covered {
        if let Dialog::Ask(opened) = &mut window.covered_dialogs[i].0 {
            opened.proposal.computer = Some(name);
        }
    }
    true
}

fn changeable(opened: &Opened, proposed: &Proposed) -> bool {
    if paired(opened) {
        opened
            .proposal
            .review
            .as_ref()
            .is_some_and(|review| proposed.paired_changeable(review.decision.hire_decision()))
    } else {
        proposed.changeable()
    }
}

/// Sends the answer for the card in the window `tx` acts in, once.
fn send(s: &mut App, request: Request, tx: &mut Tx) {
    let Some(review) =
        current(s, tx.window_key()).and_then(|opened| opened.proposal.review.clone())
    else {
        return;
    };
    let opening = review.opening.clone();
    let at = review.at.place.clone();
    s.data.proposal_operations.start(review, request.clone());
    source::send(s, tx.window_key(), Call::Answer(request, at), opening);
    if !s.data.agent_dialogs.replies.is_empty() {
        tx.wake_after(std::time::Duration::ZERO);
    }
    tx.instant();
}

fn reviewed_operation(
    opened: &Opened,
    op: alfonso_core::gate::Operation,
) -> alfonso_core::gate::Operation {
    let mut op = super::send::bound_at(opened, op);
    op.target = format!(
        "{:?}",
        (
            &opened.proposal.opening,
            opened.proposal.control_revision,
            &op.target
        )
    );
    op
}

fn may_send(s: &App, opened: &Opened, request: &Request) -> bool {
    opened
        .proposal
        .review
        .as_ref()
        .is_some_and(|review| s.data.proposal_operations.may_send(review, request))
}

/// An answer one press authorises: Hire's Approve, or the reply field's
/// Decline with the words in it (`reply`), which core keeps off an approval.
fn answer(s: &mut App, control: &'static str, answer: Answer, reply: Option<&str>, tx: &mut Tx) {
    let Some(opened) = current(s, tx.window_key()) else {
        return;
    };
    let at = now_ms();
    let Some((operation, request)) = opened.proposal.card.request(&opened.id, answer, reply, at)
    else {
        return;
    };
    let operation = reviewed_operation(opened, operation);
    if !may_send(s, opened, &request) || !s.allows(control, &operation, tx) {
        return;
    }
    start(s, tx.window_key(), answer, request.clone());
    send(s, request, tx);
}

/// Hire's press: the approval, with the person's picks when the persona
/// offers lists. Nothing goes while a list waits for its picks.
fn approve(s: &mut App, tx: &mut Tx) {
    let Some(opened) = current(s, tx.window_key()) else {
        return;
    };
    let Decision::Hire(proposed) = decision(opened) else {
        return;
    };
    let at = now_ms();
    let Some((operation, request)) = opened
        .proposal
        .card
        .approve(&opened.id, &proposed.picks, at)
    else {
        return;
    };
    let operation = reviewed_operation(opened, operation);
    if !may_send(s, opened, &request) || !s.allows(HIRE, &operation, tx) {
        return;
    }
    start(s, tx.window_key(), Answer::Approve, request.clone());
    send(s, request, tx);
}

/// A press on option `id` of the list `key`: only the card's picks change.
fn pick(s: &mut App, key: &str, id: &str, tx: &mut Tx) {
    if current(s, tx.window_key()).is_none() {
        return;
    }
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    let Decision::Hire(proposed) = decision(opened) else {
        return;
    };
    let Some(section) = proposed.picks.iter().find(|one| one.key == key).cloned() else {
        return;
    };
    if opened.proposal.card.pick(&section, id) {
        opened.proposal.control_revision += 1;
        tx.instant();
    }
}

/// Read…: a written persona's Markdown opens under its row, or closes;
/// a Catalog persona opens in the Catalog, as the configuration page's
/// Install… does, with the dialogs closed first.
fn read_persona(s: &mut App, tx: &mut Tx) {
    let Some(opened) = current(s, tx.window_key()) else {
        return;
    };
    let Decision::Hire(proposed) = decision(opened) else {
        return;
    };
    match &proposed.persona {
        Persona::Composed(_) => {
            let at = super::persona_text(&opened.held.borrow(), paired(opened));
            if let Some(at) = at {
                if paired(opened) {
                    let place = opened.proposal.review.as_ref().unwrap().at.place.clone();
                    let at =
                        alfonso_core::panes::document::toggle_attachment(opened.reading_at, at);
                    super::set_paired_reading(s, at, place, tx);
                } else {
                    super::press_attachment(s, at, tx);
                }
            }
        }
        Persona::Catalog(package) if !paired(opened) => {
            let pick = alfonso_core::panes::catalog::Pick::Package(package.package.clone());
            while s.windows.get(tx.window_key()).dialog.is_some() {
                s.close_dialog(tx.window_key());
            }
            s.open_view_keyed(alfonso_core::panes::catalog::TITLE, tx);
            let own = &mut s.windows.get_mut(tx.window_key()).panes.catalog;
            if own.pick.as_ref() != Some(&pick) {
                own.pick = Some(pick);
            }
        }
        _ => {}
    }
}

fn start(s: &mut App, which: impl Which, answer: Answer, request: Request) {
    if let Some(opened) = opened_mut(s, which) {
        opened.proposal.card.start(answer, request);
        opened.proposal.assistive_ready = false;
        opened.proposal.retirement = None;
        opened.proposal.control_revision += 1;
    }
}

fn retry(s: &mut App, tx: &mut Tx) {
    let Some(opened) = current(s, tx.window_key()) else {
        return;
    };
    let Some((operation, request)) = opened.proposal.card.retry() else {
        return;
    };
    let answer = match request.params()["answer"].as_str() {
        Some("Decline") => Answer::Decline,
        _ => Answer::Approve,
    };
    let operation = reviewed_operation(opened, operation);
    if !may_send(s, opened, &request) || !s.allows(RETRY, &operation, tx) {
        return;
    }
    start(s, tx.window_key(), answer, request.clone());
    send(s, request, tx);
}

/// Decline: the reply field takes the card's presses' place, with any words
/// kept from before, and the keyboard goes to it. Nothing is sent yet.
fn open_reply(s: &mut App, tx: &mut Tx) {
    if current(s, tx.window_key()).is_none() {
        return;
    }
    let Some(opened) = opened_mut(s, tx.window_key()).filter(|opened| opened.proposal.card.open())
    else {
        return;
    };
    opened.proposal.replying = true;
    opened.proposal.control_revision += 1;
    crate::ui::focus_when_shown(tx, REPLY);
    tx.instant();
}

/// Back, or Esc, from the reply field to the card's own presses. The words
/// stay kept for the next Decline. False when the field isn't open.
fn back(s: &mut App, tx: &mut Tx) -> bool {
    let Some(opened) = opened_mut(s, tx.window_key()).filter(|opened| replying(opened)) else {
        return false;
    };
    opened.proposal.replying = false;
    opened.proposal.control_revision += 1;
    crate::ui::focus_when_shown(tx, DECLINE);
    tx.instant();
    true
}

/// Whether the reply field is open and its words can still change.
fn replying(opened: &Opened) -> bool {
    opened.proposal.replying && opened.proposal.card.open()
}

/// The reply field's Decline: answers "Decline" with the words in the field,
/// as the person last saw them in this window, or with none when it's empty.
fn send_decline(s: &mut App, tx: &mut Tx) {
    let Some(opened) = current(s, tx.window_key()).filter(|opened| replying(opened)) else {
        return;
    };
    let Some(ask) = opened.proposal.reply_key.clone() else {
        return;
    };
    // Another window may have changed the words since this one drew them;
    // this one then shows them again and sends nothing.
    if !super::showed_fields(s, tx.window_key(), &ask, &[REPLY_FIELD]) {
        tx.instant();
        return;
    }
    let reply = crate::shown::Shown::peek(&s.panes.ask_dialog).written(&ask, REPLY_FIELD);
    answer(s, SEND_DECLINE, Answer::Decline, Some(&reply), tx);
}

/// Change first: the hire form, filled from the proposal, takes the dialog's
/// place. Its Hire answers the proposal with the changes.
fn change_first(s: &mut App, tx: &mut Tx) {
    let Some(opened) = current(s, tx.window_key()).filter(|opened| opened.proposal.card.open())
    else {
        return;
    };
    let Decision::Hire(proposed) = decision(opened) else {
        return;
    };
    if !changeable(opened, proposed) {
        return;
    }
    let Some(review) = opened.proposal.review.clone() else {
        return;
    };
    let picked = opened
        .proposal
        .card
        .picked
        .shown(&proposed.picks)
        .into_iter()
        .map(|(list, labels)| {
            let labels = labels.into_iter().map(str::to_owned).collect();
            (list.to_owned(), labels)
        })
        .collect();
    let proposer = {
        let held = opened.held.borrow();
        alfonso_core::panes::ask_dialog::asker_name(&held, s.model.agent(&held.agent)).to_string()
    };
    let proposed = proposed.clone();
    let head = hire_rules::Head {
        id: review.asker.clone(),
        name: proposer,
    };
    crate::dialog::hire::open_reviewed_change(s, review, &proposed, head, picked, tx);
}

/// The approval a finished hold, or a screen reader's second activation,
/// sends for a proposed retirement.
pub(crate) fn send_hold(s: &mut App, request: Request, tx: &mut Tx) {
    if !current(s, tx.window_key()).is_some_and(|opened| {
        opened.proposal.retirement.as_ref() == Some(&request)
            && opened.proposal.card.open()
            && matches!(decision(opened), Decision::Retire { .. })
            && may_send(s, opened, &request)
    }) {
        return;
    }
    start(s, tx.window_key(), Answer::Approve, request.clone());
    send(s, request, tx);
}

fn hold_request(s: &App, which: impl Which) -> Option<(alfonso_core::gate::Operation, Request)> {
    let opened = current(s, which)?;
    if !matches!(decision(opened), Decision::Retire { .. }) {
        return None;
    }
    opened
        .proposal
        .card
        .request(&opened.id, Answer::Approve, None, now_ms())
        .filter(|(_, request)| may_send(s, opened, request))
        .map(|(op, request)| (reviewed_operation(opened, op), request))
}

fn hold_down(s: &mut App, input: Input, press: Press, tx: &mut Tx) {
    if let Some((operation, request)) = hold_request(s, tx.window_key()) {
        if let Some(opened) = opened_mut(s, tx.window_key()) {
            opened.proposal.assistive_ready = false;
            opened.proposal.retirement = Some(request.clone());
        }
        s.begin_agent_hold(HOLD, operation, input, press, Some(request), tx);
    }
}

fn hold_activate(s: &mut App, tx: &mut Tx) {
    if !tx.assistive_press() || s.windows.get(tx.window_key()).holds.is_holding() {
        tx.live_only();
        return;
    }
    let Some((operation, request)) = hold_request(s, tx.window_key()) else {
        return;
    };
    crate::source::screen_reader::settle(s, tx.window_key());
    let ready = opened(s, tx.window_key()).is_some_and(|opened| opened.proposal.assistive_ready);
    if ready || s.confirmed(tx.window_key(), &operation, Press::Assistive) {
        if s.allows_press(tx.window_key(), HOLD, &operation, Press::Assistive) {
            if let Some(opened) = opened_mut(s, tx.window_key()) {
                opened.proposal.retirement = Some(request.clone());
            }
            send_hold(s, request, tx);
        }
    } else if s
        .windows
        .get(tx.window_key())
        .gate
        .check_press(Press::Assistive, crate::gate::now(s))
        .is_ok()
        && let Some(opened) = opened_mut(s, tx.window_key())
    {
        // The first activation leaves no authorization a key or a pointer
        // press might spend.
        opened.proposal.assistive_ready = true;
        tx.instant();
    }
}

fn hold_input(key: &rune::Key) -> Option<Input> {
    match key {
        rune::Key::Enter => Some(Input::Enter),
        rune::Key::Text(text) if text == " " => Some(Input::Space),
        _ => None,
    }
}

/// Holding Return or Space on the button, or the pointer on it, for three
/// seconds approves the retirement; letting go sooner sends nothing.
fn bind_hold(button: El, opened: &Opened) -> El {
    let opening = opened.proposal.opening.clone();
    let down_opening = opening.clone();
    let key_opening = opening.clone();
    let revision = opened.proposal.control_revision;
    button
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if opening_shown(s, tx, &opening, revision) {
                hold_activate(s, tx);
            }
        })
        .on_drag(move |s: &mut App, drag, tx| match drag.phase {
            Phase::Down if opening_shown(s, tx, &down_opening, revision) => hold_down(
                s,
                Input::Pointer,
                Press::of_pointer(false, drag.clicks as usize),
                tx,
            ),
            Phase::Up => {
                if s.release_stop_everything(tx.window_key(), Input::Pointer) {
                    tx.instant();
                }
            }
            Phase::Down | Phase::Move => {}
        })
        .on_key(move |s: &mut App, ev, tx| {
            let Some(input) = hold_input(&ev.key) else {
                return false;
            };
            if ev.mods == Mods::default()
                && !tx.key_repeat()
                && opening_shown(s, tx, &key_opening, revision)
            {
                let press = s.press_kind(HOLD, tx);
                hold_down(s, input, press, tx);
            }
            true
        })
        .on_key_up(|s: &mut App, ev, tx| {
            let released = hold_input(&ev.key)
                .is_some_and(|input| s.release_stop_everything(tx.window_key(), input));
            if released {
                tx.instant();
            }
            released
        })
        .on_focus_change(|s: &mut App, focused, tx| {
            if !focused {
                s.release_stop_everything(tx.window_key(), Input::Enter);
                s.release_stop_everything(tx.window_key(), Input::Space);
            }
        })
        .on_physical_input(|s: &mut App, event, tx| {
            if matches!(event, PhysicalInput::FocusLost) {
                s.cancel_stop_everything(tx.window_key());
            }
            false
        })
}

/// The card's keys come before the ask's own: it has no numbered options.
/// While the reply field is open, Esc goes back to the card's presses and
/// Cmd+Return (Ctrl+Return off macOS) sends the decline from anywhere in
/// the card, including the reply field.
pub(crate) fn proposal_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(opened) = opened(s, tx.window_key()) else {
        return false;
    };
    if !replying(opened) {
        return opened
            .document
            .as_ref()
            .is_some_and(super::super::document::Opened::is_paired_persona)
            && super::super::document::before_key(s, ev, tx);
    }
    if ev.key == Key::Escape && ev.mods == Mods::default() {
        return back(s, tx);
    }
    let chord = ev.key == Key::Enter && ev.mods.cmd && !ev.mods.alt && !ev.mods.shift;
    if chord {
        if !tx.key_repeat() {
            send_decline(s, tx);
        }
        return true;
    }
    false
}

fn poll_paired(s: &mut App, which: WindowId) -> bool {
    let Some(opened) = current(s, which).filter(|opened| {
        // A card that took a kept answer over shows its proposal as well.
        let card = &opened.proposal.card;
        (card.open() || card.retry().is_some()) && opened.proposal.paired_reads.is_none()
    }) else {
        return false;
    };
    let Decision::Hire(proposed) = decision(opened) else {
        return false;
    };
    let review = opened
        .proposal
        .review
        .as_ref()
        .expect("a current card is reviewed");
    if !matches!(review.at.place, WritePlace::Paired { .. }) {
        return false;
    }
    let at = review.at.place.clone();
    let opening = review.opening.clone();
    let reads = PairedReads::start(&proposed.persona);
    let preview = reads
        .preview
        .as_ref()
        .map(|(id, _)| Call::Preview(id.clone()));
    opened_mut(s, which)
        .expect("the card is uncovered")
        .proposal
        .paired_reads = Some(Box::new(reads));
    for call in [Some(Call::Enumerate), Some(Call::Personas), preview]
        .into_iter()
        .flatten()
    {
        source::send_at(s, which, call, opening.clone(), at.clone());
    }
    true
}

/// Reads optional facts for a paired hire card once. Reads an approved
/// proposal's outcome separately while Prefrontal is carrying it out.
pub(crate) fn proposal_poll(s: &mut App, which: WindowId) -> bool {
    let located = locate_issuer(s, which);
    let stale = |dialog: &Dialog| match dialog {
        Dialog::Ask(opened) if opened.proposal.stale.is_none() => {
            let state = &opened.proposal;
            state
                .review
                .as_ref()
                .and_then(|review| review.stale(&s.data, &state.card.stage))
        }
        _ => None,
    };
    let window = s.windows.get(which);
    let top = window.dialog.as_ref().and_then(stale);
    let covered: Vec<_> = window
        .covered_dialogs
        .iter()
        .enumerate()
        .filter_map(|(i, (dialog, _))| Some((i, stale(dialog)?)))
        .collect();
    let stale_changed = top.is_some() || !covered.is_empty();
    if stale_changed {
        let window = s.windows.get_mut(which);
        if let (Some(words), Some(Dialog::Ask(opened))) = (top, window.dialog.as_mut()) {
            opened.proposal.stale = Some(words);
        }
        for (i, words) in covered {
            if let Dialog::Ask(opened) = &mut window.covered_dialogs[i].0 {
                opened.proposal.stale = Some(words);
            }
        }
    }
    let changed = take_over(s, which) || stale_changed || located;
    let changed = poll_paired(s, which) || changed;
    let changed = remember_computers(s, which) || changed;
    let fleet = crate::shown::Shown::version(&s.data.fleet);
    let Some(opened) = opened(s, which) else {
        return changed;
    };
    let state = &opened.proposal;
    let Some(review) = state.review.as_ref() else {
        return changed;
    };
    let again = state.read_at.is_some_and(|seen| seen != fleet);
    if !state.card.outcome_due() && !again {
        return changed;
    }
    let link_current = review.link_current(&s.data);
    let ask = review.key.id.clone();
    let opening = review.opening.clone();
    let at = review.at.place.clone();
    let decision = review.decision.clone();
    let observed_agent = state.card.observed_agent().map(str::to_owned);
    let opened = opened_mut(s, which).expect("the card reading");
    if again {
        opened.proposal.read_at = None;
        if !opened.proposal.card.read_again() {
            return changed;
        }
    }
    opened.proposal.card.start_outcome();
    if !link_current {
        return opened
            .proposal
            .card
            .finish_outcome(Err(alfonso_core::wire::agent_details::Failure::Unanswered));
    }
    opened.proposal.read_at = Some(fleet);
    source::send(
        s,
        which,
        Call::Outcome {
            request: alfonso_core::wire::hire::read_proposal(&ask),
            at,
            decision,
            observed_agent,
        },
        opening,
    );
    true
}

/// A retired card still holds what it reviewed. Looking up its issuer
/// explains where the proposal went, but cannot make the card writable.
fn locate_issuer(s: &mut App, which: WindowId) -> bool {
    use alfonso_core::wire::change_move::Refusal;
    use alfonso_core::wire::review_moves::Home;

    let Some(opened) = opened(s, which).filter(|opened| opened.proposal.looking_for_issuer) else {
        return false;
    };
    let agent = &opened.taken.agent;
    let from = opened
        .proposal
        .review
        .as_ref()
        .and_then(|review| review.at.place.computer());
    let Some(Home::Computer(home)) = s.data.home_looked_up(agent) else {
        return false;
    };
    let moved = (home.as_deref() != from).then(|| {
        s.data
            .change_move_words(agent, &Refusal::Moved { holder: None }, from)
    });
    let opened = opened_mut(s, which).expect("the proposal is still open");
    opened.proposal.looking_for_issuer = false;
    opened.proposal.moved = moved;
    true
}

pub(crate) fn covered_sender(s: &App, opening: &str) -> Option<WindowId> {
    s.windows.ids().into_iter().find(|&which| {
        s.windows.get(which).covered_dialogs.iter().any(|(dialog, _)| {
            matches!(dialog, Dialog::Ask(opened) if proposal_opening(opened) == Some(opening))
        })
    })
}

/// A reply to what the card in the window `which` sent or read.
pub(crate) fn proposal_answered(s: &mut App, which: WindowId, reply: Reply, tx: &mut Tx) -> bool {
    let which_state = s.windows.get(which);
    let matches = |dialog: &Dialog| matches!(dialog, Dialog::Ask(opened) if proposal_opening(opened) == Some(&reply.opening));
    let top = which_state.dialog.as_ref().is_some_and(matches);
    let covered = (!top)
        .then(|| {
            which_state
                .covered_dialogs
                .iter()
                .position(|(d, _)| matches(d))
        })
        .flatten();
    if !top && covered.is_none() {
        return false;
    }
    let card_opening = if top {
        opened(s, which)
    } else {
        covered.and_then(|i| match &which_state.covered_dialogs[i].0 {
            Dialog::Ask(opened) => Some(opened.as_ref()),
            _ => None,
        })
    };
    let link_current = card_opening
        .and_then(|opened| opened.proposal.review.as_ref())
        .is_some_and(|review| review.link_current(&s.data));
    let reads_current =
        card_opening.is_some_and(|opened| {
            opened.proposal.stale.is_none()
                && opened.proposal.review.as_ref().is_some_and(|review| {
                    review.stale(&s.data, &opened.proposal.card.stage).is_none()
                })
        });
    let move_words = match (&reply.answer, card_opening) {
        (Answered::Answered(_, Err(refused)), Some(opened)) => {
            refused.move_refusal.as_deref().map(|refusal| {
                let agent = &opened.taken.agent;
                let from = opened
                    .proposal
                    .review
                    .as_ref()
                    .and_then(|review| review.at.place.computer());
                (
                    s.data.change_move_words(agent, refusal, from),
                    matches!(
                        refusal,
                        alfonso_core::wire::change_move::Refusal::Moved { .. }
                    ),
                )
            })
        }
        _ => None,
    };
    let which_state = s.windows.get_mut(which);
    let dialog = match covered {
        Some(i) => &mut which_state.covered_dialogs[i].0,
        None => which_state.dialog.as_mut().expect("the opening is on top"),
    };
    let Dialog::Ask(opened) = dialog else {
        return false;
    };
    let card = &mut opened.proposal.card;
    match reply.answer {
        Answered::Answered(request, mut result) => {
            let missing = result.as_ref().is_err_and(|refused| refused.missing);
            if let (Some((words, _)), Err(refused)) = (&move_words, &mut result) {
                refused.reason.clone_from(words);
            }
            if !card.finish(&request, result) {
                return false;
            }
            if let Some((words, true)) = move_words {
                opened.proposal.moved = Some(words);
                s.data.refresh_holder(&opened.taken.agent);
            } else if missing && !opened.taken.agent.is_empty() {
                opened.proposal.looking_for_issuer = true;
                s.data.refresh_holder(&opened.taken.agent);
            }
            opened.proposal.control_revision += 1;
            let focus = if card.retry().is_some() {
                RETRY
            } else if replying(opened) {
                // Refused: the words stay in the field for the next press.
                REPLY
            } else {
                crate::dialog::CLOSE_BUTTON
            };
            if top {
                crate::ui::focus_when_shown(tx, focus);
            }
            // Only a taken decline clears the words of the decision it
            // actually answered. Another revision has its own draft key.
            if matches!(
                opened.proposal.card.stage,
                rules::Stage::Taken(Answer::Decline, _)
            ) && let Some(ask) = opened.proposal.reply_key.clone()
            {
                s.panes.ask_dialog.forget(&mut s.drafts, &ask);
            }
            true
        }
        // The connection can change between decoding the reply and showing
        // it, even while another dialog covers the card.
        Answered::Outcome(result) => card.finish_outcome(if link_current {
            result
        } else {
            Err(alfonso_core::wire::agent_details::Failure::Unanswered)
        }),
        answer @ (Answered::Enumerated(_) | Answered::Personas(_) | Answered::Preview(..))
            if reads_current =>
        {
            let Some(Decision::Hire(proposed)) = &opened.taken.hire else {
                return false;
            };
            opened
                .proposal
                .paired_reads
                .as_mut()
                .is_some_and(|reads| reads.finish(proposed, answer))
        }
        _ => false,
    }
}

/// The card's question as a picture shows it after the person answered
/// `answer` and Prefrontal took it. Nothing is sent.
pub(crate) fn scene_answered(s: &mut App, answer: Answer) {
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window) {
        let request = alfonso_core::wire::hire::answer(&opened.id, answer, None, 0);
        opened.proposal.card.start(answer, request.clone());
        opened.proposal.card.finish(&request, Ok(()));
    }
}

/// The card as a picture shows it after the person picked option `id` of
/// the list `key`. Nothing is sent.
pub(crate) fn scene_pick(s: &mut App, key: &str, id: &str) {
    let window = s.windows.first_id();
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let Decision::Hire(proposed) = decision(opened) else {
        return;
    };
    if let Some(section) = proposed.picks.iter().find(|one| one.key == key).cloned() {
        opened.proposal.card.pick(&section, id);
    }
}

/// The card as a picture shows it after Decline, with `reply` written in
/// the field. Nothing is sent or saved.
pub(crate) fn scene_replying(s: &mut App, reply: &str) {
    let window = s.windows.first_id();
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    opened.proposal.replying = true;
    let ask = opened
        .proposal
        .reply_key
        .clone()
        .unwrap_or_else(|| opened.id.clone());
    let words = alfonso_core::drafts::Draft {
        text: reply.to_owned(),
        ..Default::default()
    };
    super::set_field(s, &ask, REPLY_FIELD, words);
}

/// The card as a picture shows it after the field's Decline went with
/// `reply` and Prefrontal refused it as `refused`. Nothing is sent.
pub(crate) fn scene_refused(s: &mut App, reply: &str, refused: Refused) {
    scene_replying(s, reply);
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window) {
        let request = alfonso_core::wire::hire::answer(&opened.id, Answer::Decline, Some(reply), 0);
        opened.proposal.card.start(Answer::Decline, request.clone());
        opened.proposal.card.finish(&request, Err(refused));
    }
}

/// A paired card as a picture shows it once the computer that filed it has
/// answered its reads with `answers`. Nothing is read or sent.
pub(crate) fn scene_paired_reads(s: &mut App, answers: Vec<Answered>) {
    let window = s.windows.first_id();
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let Decision::Hire(proposed) = decision(opened).clone() else {
        return;
    };
    let mut reads = PairedReads::start(&proposed.persona);
    for answer in answers {
        reads.finish(&proposed, answer);
    }
    opened.proposal.paired_reads = Some(Box::new(reads));
}

/// Change first pressed on the card open in the first window, as a picture
/// shows it: the hire form takes the card's place. Nothing is read or sent.
pub(crate) fn scene_change_first(s: &mut App) {
    change_first(s, &mut Tx::default());
}

fn button(
    s: &App,
    opened: &Opened,
    key: &'static str,
    label: &str,
    weight: Weight,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    let opening = opened.proposal.opening.clone();
    let revision = opened.proposal.control_revision;
    foot_action(s, key, label, weight).bind(|el| {
        // Replacing the control's parent ends a press begun on an older
        // version, even if a changing pick or reply later returns to its
        // previous value. Keep the child's key for focus and key hints.
        row().key(format!("{key}-{opening}-{revision}")).child(
            el.focusable(true)
                .tab_index(BODY_TAB)
                .keyboard_focus_only()
                .press_on_return()
                .cursor(rune::Cursor::Pointer)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    if opening_shown(s, tx, &opening, revision) {
                        action(s, tx);
                    }
                }),
        )
    })
}

fn opening_shown(s: &App, tx: &Tx, opening: &str, revision: u64) -> bool {
    opened(s, tx.window_key()).is_some_and(|opened| {
        opened.proposal.opening == opening && opened.proposal.control_revision == revision
    })
}

/// A row's own small button, beside its words: a compact plain button in
/// the Ask dialog's flat style. A click moves the keyboard onto it, as it
/// always has; the shared button otherwise takes the keyboard only from
/// Tab.
fn small_button(
    s: &App,
    opened: &Opened,
    key: &'static str,
    label: &str,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let opening = opened.proposal.opening.clone();
    let revision = opened.proposal.control_revision;
    crate::ui::action::button(
        &s.palette,
        label,
        Weight::Plain,
        crate::ui::action::Size::Compact,
        true,
    )
    .focus_on_press()
    .on_press(move |s: &mut App, tx: &mut Tx| {
        if opening_shown(s, tx, &opening, revision) {
            action(s, tx);
        }
    })
    .key(key)
    .tab_index(BODY_TAB)
}

fn fact(
    s: &App,
    key: String,
    label: &str,
    value: El,
    sub: Option<String>,
    button: Option<El>,
) -> El {
    let p = &s.palette;
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .gap(S16)
        .px(20.)
        .py(S8)
        .child(
            frame_text(label, 13., 18., REGULAR, p.ink_3)
                .w(120.)
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .role("group")
                .label(match &sub {
                    Some(sub) => format!("{label}: {sub}"),
                    None => label.to_owned(),
                })
                .child(value)
                .children(sub.map(|sub| words(sub, 12., p.ink_3))),
        )
        .children(button)
}

fn words(value: impl Into<String>, size: f32, ink: rune::Color) -> El {
    rune::text(value.into())
        .font(rune::TextStyle::new(size, REGULAR).lh(size * crate::panes::LINE_HEIGHT))
        .color(ink)
        .min_w(0.)
        .wrap()
}

/// The persona's title and where it comes from, as the app last read it for
/// any Alfonso, else its id.
fn persona_words(s: &App, id: &str) -> Option<(String, Option<&'static str>)> {
    s.data
        .details
        .by_agent
        .values()
        .filter_map(|details| details.persona.as_ref())
        .find(|persona| persona.id == id)
        .map(|persona| {
            let source = matches!(persona.source, PersonaSource::Builtin).then_some("Built in");
            (persona.title.clone(), source)
        })
}

/// The Persona row's words for the proposal's persona, from what the app
/// holds: a built-in persona's title, the one a written persona is built
/// on, or a Catalog persona's publisher as the Catalog names it.
fn persona_row(s: &App, proposed: &Proposed, head: &str) -> (String, Option<String>) {
    let titled = match &proposed.persona {
        Persona::Builtin(id) => persona_words(s, id),
        Persona::Composed(composed) => composed
            .extends
            .as_deref()
            .and_then(|base| persona_words(s, base)),
        Persona::Catalog(_) => None,
    };
    let publisher = match &proposed.persona {
        Persona::Catalog(package) => s
            .data
            .cloud_catalog
            .packages
            .iter()
            .flatten()
            .find(|listed| listed.name == package.package)
            .map(alfonso_core::panes::catalog::publisher),
        _ => None,
    };
    let known = rules::Known {
        title: titled
            .as_ref()
            .map(|(title, source)| (title.as_str(), *source)),
        publisher: publisher.as_deref(),
    };
    rules::persona_words(&proposed.persona, known, head, true)
}

/// The title of the item a proposed change names, from what existing
/// Alfonsos were last read to be made of: the proposer's own configuration,
/// else any Alfonso's for a capability or a flow.
///
/// A skill's id in an Alfonso's skill inventory is opaque and names a row of
/// that inventory alone, so a skill is titled only from the proposer's own
/// inventory. A row with the same id in another Alfonso's inventory is not
/// evidence of the same skill, and the card shows the proposal's id instead.
fn item_title(data: &Data, proposer: &str, kind: &str, id: &str) -> Option<String> {
    let title = |read: &Configuration| alfonso_title(read, kind, id);
    let held = &data.configurations;
    let own = held
        .of(proposer)
        .and_then(|followed| followed.read.as_ref())
        .and_then(title);
    if kind == "skill" {
        return own;
    }
    own.or_else(|| held.reads().find_map(title))
}

/// An item's title in the read of an existing Alfonso (by `agentId`). Its
/// skills are the rows of its skill inventory, matched by their exact id; the
/// persona's skill lists the same answer may also carry are never used, and
/// with no readable inventory no skill has a title.
fn alfonso_title(read: &Configuration, kind: &str, id: &str) -> Option<String> {
    match kind {
        "skill" => read
            .skill_inventory
            .as_ref()?
            .items
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.title.clone()),
        _ => persona_title(read, kind, id),
    }
}

/// An item's title in the read of a persona (by `personaId`), such as the
/// preview of a hire on a paired computer: skills come from the persona's
/// own skill lists.
fn persona_title(read: &Configuration, kind: &str, id: &str) -> Option<String> {
    match kind {
        "capability" => read
            .capabilities()
            .find(|item| item.tag == id)
            .map(|item| item.title.clone()),
        "flow" => read
            .flows()
            .find(|item| item.package == id)
            .map(|item| item.title.clone()),
        "skill" => read
            .skills()
            .find(|item| item.id == id)
            .map(|item| item.title.clone()),
        _ => None,
    }
}

/// The Catalog persona's lists under their caption, each a card of radio
/// buttons or checks in the card's keyboard order, and what Approve does
/// with them.
fn picks_section(s: &App, opened: &Opened, sections: &[Section], active: bool) -> Vec<El> {
    if sections.is_empty() {
        return Vec::new();
    }
    let p = &s.palette;
    let card = &opened.proposal.card;
    let ready = card.picked.complete(sections);
    let mut drawn = vec![
        frame_text(picks::TITLE.to_uppercase(), 11., 14., MEDIUM, p.ink_3)
            .key("proposal-picks")
            .px(20.)
            .pt(S12),
    ];
    for section in sections {
        let single = picks::single(section);
        let options = section.options.iter().map(|option| {
            let on = card.picked.is_on(section, &option.id);
            let enabled = active && card.open() && (on || card.picked.takes_more(section));
            let (key, id) = (section.key.clone(), option.id.clone());
            let opening = opened.proposal.opening.clone();
            let revision = opened.proposal.control_revision;
            let control = row()
                .key(pick_key(&section.key, &option.id))
                .role(if single { "radio" } else { "checkbox" })
                .label(option.label.clone())
                .checked(on)
                .focusable(enabled)
                .disabled(!enabled)
                .tab_index(BODY_TAB)
                .keyboard_focus_only()
                .cursor(if enabled {
                    rune::Cursor::Pointer
                } else {
                    rune::Cursor::Default
                })
                .gap(S10)
                .center_y()
                .child(mark(s, on, single, enabled))
                .child(words(option.label.clone(), 13., p.ink).shrink());
            if enabled {
                crate::ui::pressable(control, move |s, tx| {
                    if opening_shown(s, tx, &opening, revision) {
                        pick(s, &key, &id, tx);
                    }
                })
            } else {
                control
            }
        });
        drawn.push(
            col()
                .key(format!("proposal-list-{}", section.key))
                .role(if single { "radiogroup" } else { "group" })
                .label(section.label.clone())
                .mx(20.)
                .mt(8.)
                .px(14.)
                .py(S10)
                .gap(S8)
                .radius(10.)
                .fill(p.sheet)
                .border(1., p.rule)
                .border_layout()
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S12)
                        .center_y()
                        .a11y_hidden()
                        .child(
                            frame_text(section.label.clone(), 13., 18., MEDIUM, p.ink)
                                .min_w(0.)
                                .grow(1.)
                                .shrink()
                                .truncate(),
                        )
                        .child(frame_text(
                            picks::choose(section),
                            12.,
                            16.,
                            REGULAR,
                            p.ink_3,
                        )),
                )
                .children(options),
        );
    }
    let (note, ink) = if ready {
        (picks::READY, p.ink_3)
    } else {
        (picks::WAITING, p.page_warning)
    };
    drawn.push(
        words(note, 12., ink)
            .key("proposal-picks-note")
            .px(20.)
            .pt(S8),
    );
    drawn
}

/// An option's tick box or round mark: filled while picked, faint while the
/// list takes no more.
fn mark(s: &App, on: bool, round: bool, enabled: bool) -> El {
    let p = &s.palette;
    if round {
        round_mark(p, on, on || enabled)
    } else {
        tick_box(p, on, on || enabled)
    }
}

fn place_name(s: &App, placement: &Placement) -> Option<String> {
    let place = match placement {
        Placement::Cto { workspace, .. } => crate::dialog::hire::cto_place(s, workspace),
        Placement::Head { project } | Placement::Hire { project } => {
            crate::dialog::hire::project_place(s, project)
        }
    }?;
    Some(place.name)
}

/// Whether the registry says the project a proposal hires into was made
/// with no folder, so its Alfonso starts in a private one.
fn private(s: &App, placement: Option<&Placement>) -> bool {
    placement
        .and_then(Placement::project)
        .and_then(|project| crate::dialog::hire::project_place(s, project))
        .is_some_and(|place| place.folders == hire_rules::Folders::Private)
}

fn paired_persona_row(
    proposed: &Persona,
    choices: Option<&Reading<PersonaChoices>>,
    head: &str,
) -> (String, Option<String>) {
    let matched = choices.and_then(|choices| {
        let Reading::Read(choices) = choices else {
            return None;
        };
        let mut matches = choices
            .choices
            .iter()
            .map(|one| &one.persona)
            .filter(|one| match (proposed, &one.source) {
                (Persona::Builtin(id), PersonaSource::Builtin) => one.id == *id,
                (Persona::Composed(composed), PersonaSource::Builtin) => {
                    composed.extends.as_deref() == Some(&one.id)
                }
                (Persona::Catalog(frozen), PersonaSource::Catalog { package, version }) => {
                    frozen.package == *package
                        && frozen.version.as_ref().is_none_or(|v| v == version)
                }
                _ => false,
            });
        let first = matches.next()?;
        (matches.next().is_none() && !first.title.trim().is_empty()).then_some(first)
    });
    let known = rules::Known {
        title: matched.map(|one| (one.title.as_str(), Some("Built in"))),
        publisher: None,
    };
    let (mut value, mut sub) = rules::persona_words(proposed, known, head, true);
    match proposed {
        Persona::Catalog(frozen) => {
            if let Some(one) = matched {
                value.clone_from(&one.title);
                if let Some(version) = &frozen.version {
                    value.push(' ');
                    value.push_str(version);
                }
            }
        }
        Persona::Composed(_) => {
            if let Some(line) = &mut sub {
                line.push(' ');
                line.push_str(hire_rules::COMPOSED_NOT_YET);
            }
        }
        Persona::Builtin(_) if choices == Some(&Reading::Failed) => {
            sub = Some(hire_rules::NO_PERSONAS.into());
        }
        _ => {}
    }
    (value, sub)
}

fn paired_rows(
    proposed: &Proposed,
    reads: Option<&PairedReads>,
    head: &str,
    proposer: &str,
    computer: &str,
    loading: bool,
) -> Vec<rules::Row> {
    let place = reads.and_then(|reads| match &reads.place {
        Reading::Read(place) => Some(place),
        _ => None,
    });
    let name = place.and_then(PairedPlacement::name);
    let reports = matches!(&proposed.placement, Some(Placement::Hire { .. })).then_some(proposer);
    let preview = reads.and_then(|reads| reads.preview.as_ref().map(|(_, preview)| preview));
    let changes = rules::changes_row(
        &proposed.configuration,
        |kind, id| match preview {
            Some(Preview::Read(preview)) => persona_title(preview, kind, id),
            _ => None,
        },
        head,
    )
    .map(|mut row| {
        match preview {
            Some(Preview::Reading) if loading => row.value = READING.into(),
            None if reads.is_none() && loading && preview_id(&proposed.persona).is_some() => {
                row.value = READING.into();
            }
            Some(Preview::Unread(reason)) => row.value.clone_from(reason),
            _ => {}
        }
        row
    });
    let mut rows = rules::hire_rows(
        proposed,
        name,
        reports,
        paired_persona_row(&proposed.persona, reads.map(|reads| &reads.personas), head),
        changes,
        &Default::default(),
        false,
    );
    if let Some(into) = rows.iter_mut().find(|row| row.label == rules::IN)
        && name.is_none()
    {
        into.value = if proposed.placement.is_some()
            && loading
            && reads.is_none_or(|reads| reads.place == Reading::InFlight)
        {
            READING.into()
        } else {
            let target = if matches!(proposed.placement, Some(Placement::Cto { .. })) {
                "workspace"
            } else {
                "project"
            };
            format!("This {target} isn't available on {computer}.")
        };
    }
    // The local rows don't show a workspace folder; the paired list can
    // verify it. A folder in the decision stays visible even without a list.
    let folder = proposed
        .start_folder
        .as_deref()
        .or_else(|| place.and_then(PairedPlacement::proposed_folder));
    if let Some(folder) = folder
        && !rows.iter().any(|row| row.label == hire_rules::STARTS_IN)
    {
        rows.insert(
            2,
            rules::Row {
                label: hire_rules::STARTS_IN,
                value: folder.into(),
                sub: None,
            },
        );
    }
    rows
}

/// How tall a written persona's text stands under its row.
const PERSONA_TEXT_HEIGHT: f32 = 360.;

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let q = &opened.taken;
    let decision = decision(opened);
    let agent = s.model.agent(&q.agent);
    let head = alfonso_core::panes::ask_dialog::asker_name(q, agent).to_string();
    let title = rules::title(&head, decision);
    let card = &opened.proposal.card;
    let status = (!matches!(card.stage, rules::Stage::Taken(..)))
        .then(|| blocked(s, opened))
        .flatten();
    let active = status.is_none();
    let unbound = opened.issuer_key.is_none() && !s.sample();
    let rows: Vec<El> = match decision {
        Decision::Hire(proposed) => {
            let rows = if let Some(issuer) = opened
                .issuer_key
                .as_ref()
                .and_then(|key| key.issuer.as_deref())
            {
                let proposer = opened
                    .proposal
                    .review
                    .as_ref()
                    .map_or(head.as_str(), |review| {
                        s.model
                            .agent(&review.asker)
                            .map_or(review.asker.as_str(), |agent| agent.name.as_str())
                    });
                paired_rows(
                    proposed,
                    opened.proposal.paired_reads.as_deref(),
                    &head,
                    proposer,
                    &s.data.approval_computer_name(issuer),
                    active && card.open(),
                )
            } else {
                let placement = proposed.placement.as_ref();
                let reports = match placement {
                    Some(Placement::Hire { .. }) => Some(head.as_str()),
                    _ => None,
                };
                let place = placement
                    .filter(|_| !unbound)
                    .and_then(|placement| place_name(s, placement));
                let persona = if unbound {
                    rules::persona_words(&proposed.persona, rules::Known::default(), &head, true)
                } else {
                    persona_row(s, proposed, &head)
                };
                let changes = rules::changes_row(
                    &proposed.configuration,
                    |kind, id| {
                        (!unbound)
                            .then(|| item_title(&s.data, &q.agent, kind, id))
                            .flatten()
                    },
                    &head,
                );
                let isolated_names = Default::default();
                rules::hire_rows(
                    proposed,
                    place.as_deref(),
                    reports,
                    persona,
                    changes,
                    if unbound {
                        &isolated_names
                    } else {
                        &s.data.model_names
                    },
                    !unbound && private(s, placement),
                )
            };
            let mut drawn = Vec::new();
            for (at, fact_row) in rows.into_iter().enumerate() {
                let persona = fact_row.label == hire_rules::PERSONA;
                let button = if persona {
                    let readable = !unbound
                        && active
                        && match &proposed.persona {
                            Persona::Composed(_) if paired(opened) => {
                                super::paired_persona(s, opened).is_some()
                            }
                            Persona::Composed(_) => {
                                super::persona_text(&opened.held.borrow(), false).is_some()
                            }
                            Persona::Catalog(_) => !paired(opened),
                            Persona::Builtin(_) => false,
                        };
                    readable.then(|| small_button(s, opened, READ, rules::READ, read_persona))
                } else if fact_row.label == rules::CHANGES {
                    (active && !unbound && card.open() && changeable(opened, proposed))
                        .then(|| small_button(s, opened, CHANGES, hire_rules::CHANGE, change_first))
                } else {
                    None
                };
                // A folder's whole path, wrapped anywhere, as the form shows it.
                let value = words(fact_row.value, 13., p.ink);
                let value = if fact_row.label == hire_rules::STARTS_IN {
                    value.wrap_anywhere()
                } else {
                    value
                };
                drawn.push(fact(
                    s,
                    format!("proposal-fact-{at}"),
                    fact_row.label,
                    value,
                    fact_row.sub,
                    button,
                ));
                // A written persona's text opens under its row.
                if persona && let Some(document) = &opened.document {
                    drawn.push(el().w_full().min_w(0.).px(20.).py(S8).child(
                        crate::panes::document::in_ask(
                            s,
                            document,
                            hire_rules::WIDTH - 40.,
                            PERSONA_TEXT_HEIGHT,
                            opened.reading_at,
                            q,
                        ),
                    ));
                }
            }
            drawn.extend(picks_section(s, opened, &proposed.picks, active));
            drawn
        }
        Decision::Retire {
            agent: target,
            name,
        } => {
            let held = s.agent(target);
            let purpose = s
                .data
                .details
                .by_agent
                .get(target)
                .and_then(|details| details.purpose.as_deref());
            let place = held
                .map(|agent| agent.project.as_str())
                .filter(|name| !name.is_empty());
            rules::retire_rows(name, purpose, place, Some(&head))
                .into_iter()
                .enumerate()
                .map(|(at, fact_row)| {
                    let value = row()
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .children(
                            (at == 0)
                                .then(|| held.map(|agent| avatar(s, agent, 22.).a11y_hidden()))
                                .flatten(),
                        )
                        .child(words(fact_row.value, 13., p.ink).shrink());
                    fact(
                        s,
                        format!("proposal-fact-{at}"),
                        fact_row.label,
                        value,
                        fact_row.sub,
                        None,
                    )
                })
                .collect()
        }
    };
    let reason = q.why.clone().or_else(|| q.context.clone()).map(|why| {
        col()
            .key("proposal-reason")
            .mx(20.)
            .mt(8.)
            .px(S16)
            .py(S12)
            .gap(S4)
            .radius(10.)
            .fill(p.sheet_2)
            .child(frame_text(
                rules::reason_caption(&head),
                11.,
                14.,
                MEDIUM,
                p.ink_3,
            ))
            .child(words(why, 13., p.ink))
    });
    let warning = match decision {
        Decision::Retire { name, .. } => Some(
            words(rules::retire_warning(name), 12., p.ink_3)
                .key("proposal-warning")
                .px(20.)
                .pt(S12),
        ),
        Decision::Hire(_) => None,
    };
    let line = opened
        .proposal
        .moved
        .as_ref()
        .map(|words| (format!("{words} {}", rules::AFTER_MOVE), true))
        .or_else(|| {
            opened.proposal.looking_for_issuer.then(|| {
                (
                    alfonso_core::panes::change_move::cannot_read("question"),
                    true,
                )
            })
        })
        .or_else(|| {
            status
                .map(|words| (words.to_owned(), true))
                .or_else(|| card.line(decision, &head))
        })
        .map(|(line, failed)| {
            words(line, 12., if failed { p.danger } else { p.ink_2 })
                .key("proposal-line")
                .px(20.)
                .pt(S12)
        });
    // The field stays in sight, read only, while its decline is on its way
    // or waits for Try again, so the person sees the words that went.
    let reply = (opened.proposal.replying
        && (card.open()
            || card.sending()
            || card.retry().is_some()
            || opened.proposal.moved.is_some()
            || opened.proposal.looking_for_issuer))
        .then(|| reply_field(s, opened, &head, active));
    let body = col()
        .w_full()
        .min_w(0.)
        .py(S12)
        .children(rows)
        .children(reason)
        .children(warning)
        .children(reply)
        .children(line);
    let mut head_el = Head::new(s, title.clone());
    let subtitle = format!(
        "{} \u{b7} {}",
        rules::SUBTITLE,
        ago_phrase(s.model.now, q.at)
    );
    head_el.subtitle = Some(
        match opened
            .issuer_key
            .as_ref()
            .and_then(|key| key.issuer.as_deref())
        {
            Some(fingerprint) => paired_subtitle(card_computer(s, opened, fingerprint), &subtitle),
            None => subtitle,
        },
    );
    head_el.tile = agent.map(|agent| avatar(s, agent, 32.).a11y_hidden());
    head_el.close_last = true;
    Frame {
        width: hire_rules::WIDTH,
        label: status.map_or_else(|| title.clone(), |words| format!("{title}. {words}")),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head: head_el,
        body,
        foot: foot(s, opened, decision, active),
    }
}

/// The reply to the head under its caption, as the person wrote it, with a
/// warning when the reply exceeds the length limit.
fn reply_field(s: &InWindow, opened: &Opened, head: &str, active: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let draft = opened.proposal.reply_key.as_deref().unwrap_or(&opened.id);
    let key = super::draft_at(draft, REPLY_FIELD);
    // The window's own editors, or before its poll has made them, the
    // field's kept words.
    let made;
    let edit = match s.window().boxes.ask(&key) {
        Some(editor) => {
            editor.drew();
            &editor.draft.after
        }
        None => {
            made = rune::TextEdit::new(
                s.panes
                    .ask_dialog
                    .drafts
                    .get(&key)
                    .map_or("", |shared| shared.text.as_str()),
            );
            &made
        }
    };
    let label = rules::reply_label(head);
    let (ask, changed) = (draft.to_owned(), draft.to_owned());
    let opening = opened.proposal.opening.clone();
    let edit_opening = opening.clone();
    let revision = opened.proposal.control_revision;
    let writing = active && opened.proposal.card.open();
    let field = text_input(
        edit,
        TextStyle::new(13., REGULAR).lh(13. * crate::panes::LINE_HEIGHT),
    )
    .key(REPLY)
    .label(label.clone())
    .read_only(!writing)
    .color(p.ink)
    .caret(p.ink, p.text_selection)
    .w_full()
    .min_w(0.)
    .min_h(64.)
    .px(S10)
    .py(S8)
    .radius(RADIUS_CONTROL)
    .border(1., p.control_rule)
    .border_layout()
    .focus_visible_within_ring(2., 0., p.picked_rule_strong)
    .tab_index(BODY_TAB);
    let field = if writing {
        crate::chat::composer::message_input(
            field,
            move |s| &mut super::field_editor(s, window, &ask, REPLY_FIELD).after,
            move |s, tx| {
                if current(s, tx.window_key())
                    .is_some_and(|opened| opened.proposal.opening == edit_opening)
                    && super::publish_field(s, tx.window_key(), &changed, REPLY_FIELD)
                {
                    s.panes
                        .ask_dialog
                        .save_field(&mut s.drafts, &changed, REPLY_FIELD);
                    if let Some(opened) = opened_mut(s, tx.window_key()) {
                        opened.proposal.control_revision += 1;
                    }
                }
            },
            move |s, tx| {
                if opening_shown(s, tx, &opening, revision) {
                    send_decline(s, tx);
                }
            },
        )
    } else {
        field
    };
    let too_long = (!rules::reply_fits(&edit.text))
        .then(|| words(rules::REPLY_TOO_LONG, 12., p.danger).key("proposal-reply-too-long"));
    col()
        .key("proposal-reply-box")
        .w_full()
        .min_w(0.)
        .px(20.)
        .pt(S12)
        .gap(S6)
        // The field itself carries the same words for a screen reader.
        .child(frame_text(label, 13., 18., REGULAR, p.ink_3).a11y_hidden())
        .child(field)
        .children(too_long)
}

fn foot(s: &InWindow, opened: &Opened, decision: &Decision, active: bool) -> Foot {
    let mut foot = Foot::new([]);
    let card = &opened.proposal.card;
    if !active {
        return foot;
    }
    if card.retry().is_some() {
        foot.actions.push(button(
            s,
            opened,
            RETRY,
            rules::TRY_AGAIN,
            Weight::Primary,
            retry,
        ));
        return foot;
    }
    if let Some(made) = card.made().filter(|made| s.agent(made).is_some()) {
        let made = made.to_owned();
        foot.actions.push(button(
            s,
            opened,
            OPEN,
            hire_rules::OPEN,
            Weight::Primary,
            move |s, tx| {
                s.close_dialog(tx.window_key());
                s.show_alfonso(&made, tx);
            },
        ));
        return foot;
    }
    if !card.open() {
        return foot;
    }
    if opened.proposal.replying {
        foot.hints
            .extend(crate::chat::composer::message_hints(s, rules::DECLINE));
        foot.escape_action(rules::BACK);
        foot.actions.push(button(
            s,
            opened,
            BACK,
            rules::BACK,
            Weight::Plain,
            |s, tx| {
                back(s, tx);
            },
        ));
        foot.actions.push(button(
            s,
            opened,
            SEND_DECLINE,
            rules::DECLINE,
            Weight::Primary,
            send_decline,
        ));
        return foot;
    }
    for offer in rules::offers(decision) {
        let action = match (offer, decision) {
            (rules::Offer::Decline, _) => button(
                s,
                opened,
                DECLINE,
                rules::DECLINE_OPENS_REPLY,
                Weight::Plain,
                open_reply,
            ),
            (rules::Offer::ChangeFirst, Decision::Hire(proposed))
                if changeable(opened, proposed) =>
            {
                button(
                    s,
                    opened,
                    CHANGE,
                    rules::CHANGE_FIRST,
                    Weight::Plain,
                    change_first,
                )
            }
            (rules::Offer::Hire, Decision::Hire(proposed)) => button(
                s,
                opened,
                HIRE,
                &rules::hire_words(&proposed.name),
                Weight::Primary,
                approve,
            ),
            (rules::Offer::HoldToRetire, Decision::Retire { name, .. }) => {
                let label = if opened.proposal.assistive_ready {
                    alfonso_core::panes::details_dialog::ASSISTIVE_READY.to_owned()
                } else {
                    rules::hold_words(name)
                };
                foot_action(s, HOLD, &label, Weight::PlainDanger).bind(|el| {
                    bind_hold(
                        el.focusable(true)
                            .tab_index(BODY_TAB)
                            .keyboard_focus_only()
                            .cursor(rune::Cursor::Pointer),
                        opened,
                    )
                })
            }
            _ => continue,
        };
        foot.actions.push(action);
    }
    foot
}

#[cfg(test)]
mod tests {
    use super::*;
    use alfonso_core::wire::{asks, projects, snapshot::Update};
    use serde_json::{Value, json};

    const SHED: &str = "shed";

    fn pending(revision: u64) -> Pending {
        let list = serde_json::json!({"result": [{
            "requestID": "same-ask",
            "question": "Retire Cold Brew?",
            "askedAt": 10,
            "askerAgentID": "filing-head",
            "revision": revision,
            "hireDecision": {"action": "retire", "agentId": "cold-brew", "name": "Cold Brew"}
        }]});
        let (mut rows, _) = asks::pending(list.to_string().as_bytes()).unwrap();
        rows.pop().unwrap()
    }

    fn replace(data: &mut Data, issuer: Option<&str>, rows: Vec<Pending>) {
        let update = Update::All { rows, at: None };
        match issuer {
            Some(issuer) => data.asks.apply_there(issuer, update),
            None => data.asks.apply(update),
        };
    }

    fn paired_data() -> (Data, ChatAt) {
        let mut data = Data::new(alfonso_core::wire::Link::Connecting);
        data.scene_paired(SHED);
        let number = data.computer_bindings.get(SHED).unwrap().number;
        let at = ChatAt {
            place: WritePlace::Paired {
                fingerprint: SHED.into(),
                number,
            },
            key: None,
        };
        (data, at)
    }

    fn freeze(row: &Pending, at: ChatAt) -> State {
        let mut state = State::new();
        state
            .freeze(AskKey::at(&at.place, &row.ask.id), at, row)
            .unwrap();
        state
    }

    fn hire_decision() -> Value {
        json!({
            "action": "hire", "name": "Triage", "persona": "swe-head",
            "placement": {"hire": true, "project_id": "same-project-id"},
            "harness": "opencode2", "model": {"provider": "anthropic", "model": "claude-opus-4-7"},
            "start_folder": "/the/frozen/folder",
            "configuration": [{"kind": "skill", "id": "review", "checked": true}]
        })
    }

    fn hire_proposed(raw: &Value) -> Proposed {
        let Decision::Hire(proposed) = alfonso_core::wire::hire::decision(raw).unwrap() else {
            panic!("expected a hire proposal");
        };
        proposed
    }

    #[test]
    fn multiline_proposal_decline_sends_the_whole_reply_once() {
        use crate::dialog::one_holder::By;
        use crate::screen_tests::{
            click, physical_return, physical_return_with, press_text, rect_of, settle, window_of,
        };
        use alfonso_core::{input::KeyChoice, wire::Op};

        for choice in [KeyChoice::Steer, KeyChoice::NewLine] {
            let mut rt = window_of((1400., 1000.));
            let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let recorded = calls.clone();
            rt.update(move |s, _| {
                s.input.plain = choice;
                let which = s.windows.first_id();
                s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                    if op == Op::CoreAskAnswer {
                        recorded.borrow_mut().push(params);
                    }
                    Ok(br#"{"result":{}}"#.to_vec())
                }));
                let list = json!({"result":[{
                    "requestID":"hire-triage", "askerAgentID":"filing-head", "askedAt":10,
                    "revision":4, "question":"Hire Triage?", "hireDecision":hire_decision()
                }]});
                let (rows, _) = asks::pending(list.to_string().as_bytes()).unwrap();
                s.model.asks.push(rows[0].ask.clone());
                replace(&mut s.data, None, rows);
                full_listing(&mut s.data, None);
                assert!(super::super::open(s, By::Itself(which), "hire-triage"));
            });
            settle(&mut rt, 3);
            let button = rect_of(&rt, DECLINE).unwrap();
            click(&mut rt, button);
            settle(&mut rt, 3);
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.focused && e.key.as_deref() == Some(REPLY))
            );
            rt.update(|s, _| {
                *s.windows.first_mut().gate =
                    alfonso_core::gate::Gate::settled(crate::gate::now(s));
            });
            press_text(&mut rt, "Not this quarter.");
            settle(&mut rt, 2);
            let reply = opened(&rt.state, crate::state::FIRST)
                .unwrap()
                .proposal
                .reply_key
                .as_deref()
                .unwrap();
            assert_eq!(
                rt.state.panes.ask_dialog.written(reply, REPLY_FIELD),
                "Not this quarter."
            );
            physical_return(&mut rt);
            let expected = if choice == KeyChoice::NewLine {
                assert!(calls.borrow().is_empty());
                assert!(rect_of(&rt, REPLY).is_some());
                press_text(&mut rt, "Review after the move.");
                settle(&mut rt, 2);
                physical_return_with(
                    &mut rt,
                    Mods {
                        shift: true,
                        ..Mods::default()
                    },
                );
                "Not this quarter.\nReview after the move."
            } else {
                "Not this quarter."
            };
            let calls = calls.borrow();
            assert_eq!(calls.len(), 1, "{choice:?}");
            assert_eq!(calls[0]["answer"], "Decline");
            assert_eq!(calls[0]["reply"], expected);
        }
    }

    fn fact_value<'a>(rows: &'a [rules::Row], label: &str) -> Option<&'a str> {
        rows.iter()
            .find(|row| row.label == label)
            .map(|row| row.value.as_str())
    }

    #[test]
    fn paired_lines_name_the_filing_computer_and_never_its_fingerprint() {
        let rest = "Approval \u{b7} 2m ago";
        let subtitle = |sent| {
            let called = alfonso_core::computer_labels::Names::default().or_sent(SHED, sent);
            paired_subtitle(called.as_ref().map(|called| called.label()), rest)
        };
        assert_eq!(
            subtitle(Some("Workshop")),
            "Workshop \u{b7} Approval \u{b7} 2m ago"
        );
        for unnamed in [None, Some(""), Some("  "), Some(SHED), Some(" shed ")] {
            assert_eq!(
                subtitle(unnamed),
                "Paired computer \u{b7} Approval \u{b7} 2m ago",
                "{unnamed:?} is no name to show"
            );
        }
    }

    #[test]
    fn paired_card_polls_once_on_its_issuing_link_and_uses_its_rows() {
        use crate::dialog::one_holder::By;
        use crate::source::connection::testing::LinkControl;
        use crate::source::reach::fake::Recorder;

        let mut rt = crate::screen_tests::window_of((1400., 1000.));
        let paired = Recorder::new();
        let here = Recorder::new();
        let (live, link) = LinkControl::start();
        live.stand_in_here(here.conn("here"));
        paired.reply(
            "enumerate",
            br#"{"result":{"projects":[
            {"projectId":"other-id","name":"Local namesake","rootless":true},
            {"projectId":"same-project-id","name":"Filing computer's project","rootless":true}
        ]}}"#,
        );
        paired.reply(
            "agent.persona_choices",
            br#"{"result":{"choices":[{
            "id":"swe-head","title":"Paired SWE head","source":{"kind":"builtin"},
            "description":"","selectable":true
        }]}}"#,
        );
        paired.reply(
            "agent.configuration",
            br#"{"result":{
            "persona":{"id":"swe-head"},"capabilities":[],"flows":[],"skills":[{
                "id":"review","title":"Paired review skill","need":"optional",
                "checked":false,"locked":false,"delivery":"direct","deliveries":["direct"]
            }]
        }}"#,
        );
        rt.update(|s, tx| {
            let which = s.windows.first_id();
            *s.windows.get_mut(which).gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
            *s.live = Some(live);
            s.data.agent_dialogs.calls =
                Some(Box::new(|_, _| panic!("paired facts must not read Here")));
            s.data
                .computer_bindings
                .resolve([(SHED.into(), paired.link())]);
            s.data.projects.registry = Some(
                projects::listing(
                    br#"{"result":{"projects":[{
                "projectId":"same-project-id","name":"Local namesake","rootless":true
            }]}}"#,
                )
                .unwrap(),
            );
            let list = json!({"result":[{
                "requestID":"hire-here-or-there","askerAgentID":"filing-head","askedAt":10,
                "question":"Hire Triage?","hireDecision":hire_decision()
            }]});
            let (rows, _) = asks::pending(list.to_string().as_bytes()).unwrap();
            let id = rows[0].ask.id.clone();
            s.model.asks.push(rows[0].ask.clone());
            replace(&mut s.data, Some(SHED), rows);
            full_listing(&mut s.data, Some(SHED));
            assert!(super::super::open(s, By::Itself(which), &id));
            assert_eq!(
                place_name(
                    s,
                    &Placement::Hire {
                        project: "same-project-id".into()
                    }
                )
                .as_deref(),
                Some("Local namesake")
            );
            let opened = opened_mut(s, which).unwrap();
            let Decision::Hire(proposed) = decision(opened) else {
                panic!("not a hire card")
            };
            assert!(changeable(opened, proposed));
            let mut unsupported = proposed.clone();
            unsupported.harness = "pi".into();
            assert!(unsupported.changeable());
            assert!(!changeable(opened, &unsupported));

            let window = s.windows.get_mut(which);
            let card = window.dialog.take().unwrap();
            window.covered_dialogs.push((card, None));
            assert!(
                !proposal_poll(s, which),
                "covering the card must not start reads"
            );
            let window = s.windows.get_mut(which);
            *window.dialog = window.covered_dialogs.pop().map(|(card, _)| card);
            assert!(proposal_poll(s, which));
            assert!(
                !proposal_poll(s, which),
                "polling twice must not send duplicate reads"
            );

            let window = s.windows.get_mut(which);
            let card = window.dialog.take().unwrap();
            window.covered_dialogs.push((card, None));
            for _ in 0..6 {
                link.wait_for_wake();
                s.live
                    .as_ref()
                    .unwrap()
                    .take(&mut s.data, &mut s.chat_files);
                if s.data.agent_dialogs.replies.len() == 3 {
                    break;
                }
            }
            let replies = std::mem::take(&mut s.data.agent_dialogs.replies);
            assert_eq!(
                replies.len(),
                3,
                "all three read replies should reach this opening"
            );
            for reply in replies {
                let crate::source::agent_dialogs::Reply::Hire(reply) = reply else {
                    panic!("not a hire reply")
                };
                assert!(
                    proposal_answered(s, which, *reply, tx),
                    "a covered card can finish its own reads"
                );
            }
            let window = s.windows.get_mut(which);
            *window.dialog = window.covered_dialogs.pop().map(|(card, _)| card);
            assert!(
                !proposal_poll(s, which),
                "uncovering the settled card must not reread"
            );
            let card = super::opened(s, which).unwrap();
            let Decision::Hire(proposed) = decision(card) else {
                panic!("not a hire card")
            };
            let rows = paired_rows(
                proposed,
                card.proposal.paired_reads.as_deref(),
                "Head",
                "Filing head",
                "Workshop",
                true,
            );
            assert_eq!(
                fact_value(&rows, rules::IN),
                Some("Filing computer's project"),
                "only the exact paired row may name the project"
            );
            assert_eq!(
                fact_value(&rows, hire_rules::STARTS_IN),
                Some("/the/frozen/folder")
            );
            assert_eq!(
                fact_value(&rows, hire_rules::PERSONA),
                Some("Paired SWE head")
            );
            assert_eq!(
                fact_value(&rows, rules::CHANGES),
                Some("Paired review skill on")
            );
        });
        assert!(here.asked().is_empty());
        let mut calls = paired.asked();
        calls.sort_by(|a, b| a.method.cmp(&b.method));
        assert_eq!(
            calls
                .into_iter()
                .map(|call| (call.method, call.params, call.write))
                .collect::<Vec<_>>(),
            [
                (
                    "agent.configuration".into(),
                    json!({"personaId":"swe-head"}),
                    false
                ),
                ("agent.persona_choices".into(), json!({}), false),
                ("enumerate".into(), json!({}), false),
            ]
        );
    }

    #[test]
    fn paired_card_keeps_only_frozen_or_verified_folder_words() {
        let mut proposed = hire_proposed(&hire_decision());
        let rows = |proposed: &Proposed, reads: Option<&PairedReads>| {
            paired_rows(proposed, reads, "Head", "Head", "Workshop", true)
        };
        let mut reads = PairedReads::start(&proposed.persona);
        let loading = rows(&proposed, Some(&reads));
        assert_eq!(fact_value(&loading, rules::IN), Some(READING));
        assert_eq!(
            fact_value(&loading, hire_rules::STARTS_IN),
            Some("/the/frozen/folder")
        );
        assert!(reads.finish(&proposed, Answered::Enumerated(Err("denied".into()))));
        let failed = rows(&proposed, Some(&reads));
        assert_eq!(
            fact_value(&failed, rules::IN),
            Some("This project isn't available on Workshop.")
        );
        assert_eq!(
            fact_value(&failed, hire_rules::STARTS_IN),
            Some("/the/frozen/folder")
        );

        let bytes = br#"{"result":{"projects":[{"projectId":"same-project-id","name":"Project","rootless":true}],
            "workspaces":[{"workspaceId":"workspace","name":"Workspace","root":"/paired/root","approval":{"state":"approved"}}]}}"#;
        proposed.start_folder = None;
        let mut reads = PairedReads::start(&proposed.persona);
        assert!(reads.finish(
            &proposed,
            Answered::Enumerated(Ok(projects::paired_listing(bytes).unwrap()))
        ));
        assert_eq!(
            fact_value(&rows(&proposed, Some(&reads)), hire_rules::STARTS_IN),
            Some(hire_rules::start::PRIVATE)
        );
        proposed.placement = Some(Placement::Cto {
            workspace: "workspace".into(),
            reports_to: None,
        });
        let mut reads = PairedReads::start(&proposed.persona);
        assert!(reads.finish(
            &proposed,
            Answered::Enumerated(Ok(projects::paired_listing(bytes).unwrap()))
        ));
        let workspace = rows(&proposed, Some(&reads));
        assert_eq!(fact_value(&workspace, rules::IN), Some("Workspace"));
        assert_eq!(
            fact_value(&workspace, hire_rules::STARTS_IN),
            Some("/paired/root")
        );
    }

    #[test]
    fn paired_card_never_borrows_a_skill_title_from_a_different_persona() {
        let proposed = hire_proposed(&hire_decision());
        let mut reads = PairedReads::start(&proposed.persona);
        let wrong = alfonso_core::wire::agent_configuration::configuration(
            br#"{"result":{
                "persona":{"id":"other-persona"},"capabilities":[],"flows":[],"skills":[{
                    "id":"review","title":"A different choice","need":"optional",
                    "checked":false,"locked":false,"delivery":"direct","deliveries":["direct"]
                }]
            }}"#,
        )
        .unwrap();
        assert_eq!(
            persona_title(&wrong, "skill", "review").as_deref(),
            Some("A different choice")
        );
        assert!(reads.finish(&proposed, Answered::Preview("swe-head".into(), Ok(wrong))));
        let rows = paired_rows(&proposed, Some(&reads), "Head", "Head", "Workshop", true);
        let changes = fact_value(&rows, rules::CHANGES).expect("the proposed change");
        assert!(
            !changes.contains("A different choice"),
            "wrong persona supplied the title: {changes}"
        );
        assert_ne!(changes, READING);
        assert_eq!(changes, "review on");
    }

    /// A persona's own skill row in its legacy list shape.
    fn persona_skill(id: &str, title: &str) -> Value {
        json!({
            "id": id, "title": title, "need": "optional",
            "checked": false, "locked": false, "delivery": "direct", "deliveries": ["direct"]
        })
    }

    /// One synthetic skill inventory row: no recorded reply carries an
    /// inventory yet.
    fn inventory_row(id: &str, title: &str) -> Value {
        json!({
            "id": id, "title": title, "source": {"kind": "shared", "label": "Shared"},
            "personaNeed": "optional", "effective": "search", "default": "search",
            "allowed": ["off", "search", "pinned"], "override": null, "pinState": "absent"
        })
    }

    fn inventory(items: Value) -> Value {
        json!({"revision": "inventory-1", "items": items, "unavailableSources": []})
    }

    /// A synthetic answer to an existing Alfonso's read (by `agentId`). It
    /// also carries the persona's legacy skill lists, with a row under the
    /// same id as the inventory's, which such a read must never title from.
    fn alfonso_read(skill_inventory: Option<Value>) -> Configuration {
        let mut result = json!({
            "persona": {"id": "swe-head"}, "revision": 3,
            "capabilities": [{
                "tag": "toolbox", "title": "Toolbox", "checked": true, "locked": false,
                "need": "optional", "delivery": "direct", "deliveries": ["direct"],
                "state": "served", "candidates": ["toolbox-module"],
                "tools": [{"name": "one_tool", "unticked": false}]
            }],
            "flows": [],
            "skills": [
                persona_skill("review", "Legacy review"),
                persona_skill("legacy-only", "Legacy only")
            ],
            "other": {"capabilities": [], "flows": [], "skills": []}
        });
        if let Some(skill_inventory) = skill_inventory {
            result["skillInventory"] = skill_inventory;
        }
        let bytes = serde_json::to_vec(&json!({ "result": result })).unwrap();
        alfonso_core::wire::agent_configuration::agent_configuration_reply(Ok(bytes)).unwrap()
    }

    fn holding(reads: Vec<(&str, Configuration)>) -> Data {
        let mut data = Data::new(alfonso_core::wire::Link::Connecting);
        let held = Shown::quiet(&mut data.configurations);
        for (agent, read) in reads {
            held.set(agent, Ok(read));
        }
        data
    }

    #[test]
    fn an_alfonso_read_titles_a_skill_by_its_exact_inventory_row_alone() {
        let proposed = hire_proposed(&hire_decision());
        let changes = |data: &Data| {
            rules::changes_row(
                &proposed.configuration,
                |kind, id| item_title(data, "proposer", kind, id),
                "Head",
            )
            .map(|row| row.value)
        };
        let titled = holding(vec![(
            "proposer",
            alfonso_read(Some(inventory(json!([
                inventory_row("review", "Inventory review"),
                inventory_row("twin", "First twin"),
                inventory_row("twin", "Second twin")
            ])))),
        )]);
        let title = |id: &str| item_title(&titled, "proposer", "skill", id);
        assert_eq!(title("review").as_deref(), Some("Inventory review"));
        assert_eq!(changes(&titled).as_deref(), Some("Inventory review on"));
        // Only an exact id names a row; a row only the legacy list carries, or
        // an id two rows share, has no title.
        for unavailable in ["Review", " review", "legacy-only", "twin"] {
            assert_eq!(title(unavailable), None, "{unavailable:?}");
        }
        assert_eq!(
            item_title(&titled, "proposer", "capability", "toolbox").as_deref(),
            Some("Toolbox"),
            "the tools keep their titles"
        );

        // With no readable inventory the legacy rows still name nothing: here
        // none was sent, then one whose blank revision makes it unreadable.
        let mut blank = inventory(json!([inventory_row("review", "Blank")]));
        blank["revision"] = json!(" ");
        for unreadable in [None, Some(blank)] {
            let data = holding(vec![("proposer", alfonso_read(unreadable.clone()))]);
            assert_eq!(
                item_title(&data, "proposer", "skill", "review"),
                None,
                "{unreadable:?}"
            );
            assert_eq!(changes(&data).as_deref(), Some("review on"));
        }
    }

    #[test]
    fn a_skill_title_never_comes_from_another_alfonsos_inventory() {
        let other = || {
            alfonso_read(Some(inventory(json!([inventory_row(
                "review",
                "Another Alfonso's review"
            )]))))
        };
        let data = holding(vec![
            ("proposer", alfonso_read(Some(inventory(json!([]))))),
            ("other", other()),
        ]);
        assert_eq!(
            item_title(&data, "other", "skill", "review").as_deref(),
            Some("Another Alfonso's review"),
            "the row titles its own Alfonso's skill"
        );
        assert_eq!(item_title(&data, "proposer", "skill", "review"), None);
        let unheld = holding(vec![("other", other())]);
        assert_eq!(item_title(&unheld, "proposer", "skill", "review"), None);
        assert_eq!(
            item_title(&unheld, "proposer", "capability", "toolbox").as_deref(),
            Some("Toolbox"),
            "a tool's tag still names it in any Alfonso's read"
        );
    }

    #[test]
    fn a_persona_read_keeps_its_own_skill_titles_and_never_reads_an_inventory() {
        let proposed = hire_proposed(&hire_decision());
        let result = json!({
            "persona": {"id": "swe-head"}, "capabilities": [], "flows": [],
            "skills": [persona_skill("review", "Persona review")],
            "skillInventory": inventory(json!([inventory_row("review", "Inventory review")]))
        });
        let bytes = serde_json::to_vec(&json!({ "result": result })).unwrap();
        let preview =
            alfonso_core::wire::agent_configuration::preview_reply("swe-head", Ok(bytes)).unwrap();
        assert_eq!(
            persona_title(&preview, "skill", "review").as_deref(),
            Some("Persona review")
        );
        let mut reads = PairedReads::start(&proposed.persona);
        assert!(reads.finish(&proposed, Answered::Preview("swe-head".into(), Ok(preview))));
        let rows = paired_rows(&proposed, Some(&reads), "Head", "Head", "Workshop", true);
        assert_eq!(fact_value(&rows, rules::CHANGES), Some("Persona review on"));
    }

    #[test]
    fn a_paired_catalog_title_belongs_to_the_proposed_version() {
        let mut proposal = hire_decision();
        let package = "@example/catalog-persona";
        proposal["persona"] = json!({"package":package,"version":"1.0.0"});
        let proposed = hire_proposed(&proposal);
        for (version, expected) in [
            (None, "review on"),
            (Some("2.0.0"), "review on"),
            (Some("1.0.0"), "Original title on"),
        ] {
            let mut reads = PairedReads::start(&proposed.persona);
            let response = json!({"result":{
                "persona":{"id":package,"version":version},"capabilities":[],"flows":[],"skills":[{
                    "id":"review","title":"Original title","need":"optional",
                    "checked":false,"locked":false,"delivery":"direct","deliveries":["direct"]
                }]
            }});
            let preview = alfonso_core::wire::agent_configuration::configuration(
                &serde_json::to_vec(&response).unwrap(),
            )
            .unwrap();
            assert!(reads.finish(&proposed, Answered::Preview(package.into(), Ok(preview))));
            let rows = paired_rows(&proposed, Some(&reads), "Head", "Head", "Workshop", true);
            assert_eq!(
                fact_value(&rows, rules::CHANGES),
                Some(expected),
                "{version:?}"
            );
        }
    }

    #[test]
    fn paired_card_previews_catalog_packages_but_not_composed_bases() {
        let catalog =
            Persona::read(&json!({"package":"@some/catalog-persona", "version":"1.0.0"})).unwrap();
        assert_eq!(preview_id(&catalog), Some("@some/catalog-persona"));
        for extends in [None, Some("swe-head")] {
            let composed =
                Persona::read(&json!({"compose":{"title":"A written persona","extends":extends}}))
                    .unwrap();
            assert!(PairedReads::start(&composed).preview.is_none());
            let (title, line) = paired_persona_row(&composed, None, "Head");
            assert_eq!(title, "New: A written persona");
            assert!(line.unwrap().contains(hire_rules::COMPOSED_NOT_YET));
        }
    }

    #[test]
    fn exact_filing_row_survives_a_same_id_local_decoy() {
        let (mut data, at) = paired_data();
        let reviewed = pending(4);
        let state = freeze(&reviewed, at);
        let review = state.review.as_ref().unwrap();
        replace(&mut data, Some(SHED), vec![reviewed.clone()]);
        replace(&mut data, None, vec![pending(900)]);
        assert_eq!(
            review.stale(&data, &state.card.stage),
            Some(REOPEN),
            "retained rows aren't sufficient before a full read on this link"
        );
        full_listing(&mut data, Some(SHED));
        assert_eq!(review.stale(&data, &state.card.stage), None);

        let mut different = reviewed.clone();
        std::sync::Arc::make_mut(different.hire_decision.as_mut().unwrap())["unrecognized"] =
            true.into();
        assert_eq!(reviewed.ask.hire, different.ask.hire);
        replace(&mut data, Some(SHED), vec![different]);
        assert_eq!(review.stale(&data, &state.card.stage), Some(REOPEN));

        replace(&mut data, Some(SHED), vec![]);
        assert_eq!(
            review.stale(&data, &state.card.stage),
            Some(REOPEN),
            "a different issuer still lists this id"
        );
        replace(&mut data, None, vec![]);
        assert_eq!(
            review.stale(&data, &state.card.stage),
            Some(CLOSED),
            "withdrawal alone is not a move to Here"
        );
        data.computer_bindings.resolve(std::iter::empty());
        assert_eq!(
            review.stale(&data, &state.card.stage),
            Some(REOPEN),
            "link loss takes precedence over withdrawal"
        );
    }

    #[test]
    fn direct_replies_bind_the_reviewed_revision_and_decline_drafts_do_not_cross_issuers() {
        let (_, there) = paired_data();
        let here = ChatAt {
            place: WritePlace::Here,
            key: None,
        };
        let row = pending(4);
        let here = freeze(&row, here);
        let original = freeze(&row, there.clone());
        let identical = freeze(&row, there.clone());
        let replacement = freeze(&pending(5), there);
        assert_eq!(original.reply_key, identical.reply_key);
        assert_ne!(original.reply_key, here.reply_key);
        assert_ne!(original.reply_key, replacement.reply_key);
        for state in [here, original] {
            for (answer, words) in [(Answer::Approve, None), (Answer::Decline, Some("Not now."))] {
                let (_, request) = state.card.request(&row.ask.id, answer, words, 20).unwrap();
                assert_eq!(request.params()["expectedRevision"], 4);
                assert_eq!(request.params()["reply"].as_str(), words);
            }
        }
    }

    #[test]
    fn full_listing_cannot_release_an_outstanding_proposal_answer() {
        let (mut data, at) = paired_data();
        let row = pending(4);
        let state = freeze(&row, at.clone());
        let replacement = freeze(&pending(5), at);
        let review = state.review.unwrap();
        let (_, request) = state
            .card
            .request(&row.ask.id, Answer::Decline, None, 20)
            .unwrap();
        data.proposal_operations
            .start(review.clone(), request.clone());

        replace(&mut data, Some(SHED), vec![]);
        full_listing(&mut data, Some(SHED));
        assert!(
            !data
                .proposal_operations
                .may_send(replacement.review.as_ref().unwrap(), &request),
            "a full listing cannot release an in-flight answer"
        );
        assert!(
            !data
                .proposal_operations
                .finish(&replacement.opening, &request, &Ok(()))
        );
        assert!(
            data.proposal_operations
                .finish(&review.opening, &request, &Ok(()))
        );
        assert_eq!(data.proposal_operations.sent[&review.key].words(), CLOSED);
        replace(&mut data, None, vec![]);
        full_listing(&mut data, None);
        assert!(data.proposal_operations.sent.contains_key(&review.key));
        full_listing(&mut data, Some(SHED));
        assert!(!data.proposal_operations.sent.contains_key(&review.key));
    }

    /// The sentence about a lost answer speaks of a hire only where one was
    /// asked for.
    #[test]
    fn an_unconfirmed_answer_is_called_a_hire_only_where_it_approved_one() {
        let (mut data, at) = paired_data();
        for (action, answer, words) in [
            ("hire", Answer::Approve, UNCONFIRMED),
            ("hire", Answer::Decline, ANSWER_UNCONFIRMED),
            ("retire", Answer::Approve, ANSWER_UNCONFIRMED),
            ("retire", Answer::Decline, ANSWER_UNCONFIRMED),
        ] {
            let mut row = pending(4);
            if action == "hire" {
                row.hire_decision = Some(std::sync::Arc::new(hire_decision()));
            }
            let state = freeze(&row, at.clone());
            let (_, request) = state.card.request(&row.ask.id, answer, None, 20).unwrap();
            let review = state.review.unwrap();
            let operations = &mut *data.proposal_operations;
            operations.start(review.clone(), request.clone());
            let lost = Err(Refused {
                maybe_sent: true,
                ..Refused::new("The connection closed without an answer.")
            });
            assert!(operations.finish(&review.opening, &request, &lost));
            let sent = &operations.sent[&review.key];
            assert_eq!(sent.words(), words, "{answer:?} of a proposal to {action}");
            operations.sent.clear();
        }
    }

    /// The kept answer goes to a new opening of the same proposal alone, and
    /// only once nothing can confirm the first sending any more.
    #[test]
    fn a_kept_answer_is_handed_on_only_unconfirmed_and_for_the_same_proposal() {
        let (mut data, at) = paired_data();
        let row = pending(4);
        let first = freeze(&row, at.clone());
        let again = freeze(&row, at.clone()).review.unwrap();
        let changed = freeze(&pending(5), at).review.unwrap();
        let (_, request) = first
            .card
            .request(&row.ask.id, Answer::Decline, None, 20)
            .unwrap();
        let first = first.review.unwrap();
        let operations = &mut *data.proposal_operations;
        operations.start(first.clone(), request.clone());
        assert_eq!(operations.hand_on(&again), None, "still on its way");
        let lost = Err(Refused {
            maybe_sent: true,
            ..Refused::new("The connection closed without an answer.")
        });
        assert!(operations.finish(&first.opening, &request, &lost));
        assert_eq!(operations.hand_on(&changed), None, "another revision");
        assert_eq!(
            operations.hand_on(&again),
            Some((Answer::Decline, request.clone()))
        );
        assert!(operations.may_send(&again, &request));
        assert!(!operations.may_send(&first, &request));
        operations.start(again.clone(), request.clone());
        assert!(operations.finish(&again.opening, &request, &Ok(())));
        assert_eq!(operations.hand_on(&first), None, "settled");
    }

    #[test]
    fn busy_proposal_stays_with_its_window_but_another_issuer_can_open_the_same_id() {
        use crate::dialog::one_holder::{By, Held};
        let (mut rt, second) = crate::screen_tests::window_draws::two_windows();
        rt.update(move |s, _| {
            let first = s.windows.first_id();
            let second = s.windows.id_of(Some(second.as_str()));
            let row = pending(4);
            let id = row.ask.id.clone();
            s.data.scene_paired(SHED);
            replace(&mut s.data, Some(SHED), vec![row.clone()]);
            full_listing(&mut s.data, Some(SHED));
            s.model.asks.push(row.ask.clone());
            let at = s.data.ask_at(&id);
            let draft = freeze(&row, at).reply_key.unwrap();
            s.drafts.set_text(
                &alfonso_core::drafts::ask_key(&draft, REPLY_FIELD),
                "Not this quarter.".into(),
            );
            assert!(super::super::open(s, By::Itself(first), &id));
            assert_eq!(
                s.panes.ask_dialog.written(&draft, REPLY_FIELD),
                "Not this quarter."
            );
            let owner = opened_mut(s, first).unwrap();
            let key = owner.held_key().unwrap();
            let (_, request) = owner
                .proposal
                .card
                .request(&id, Answer::Decline, None, 20)
                .unwrap();
            let review = owner.proposal.review.clone().unwrap();
            owner.proposal.card.start(Answer::Decline, request.clone());
            s.data
                .proposal_operations
                .start(review.clone(), request.clone());

            assert!(super::super::open(s, By::Later(second), &id));
            assert!(
                s.window_holds(&Held::Ask(key.clone()), first),
                "an outstanding answer must not move"
            );
            assert!(opened(s, second).unwrap().proposal.observer);
            assert_eq!(blocked(s, opened(s, second).unwrap()), Some(WAITING));

            let result = Err(Refused {
                maybe_sent: true,
                ..Refused::new("The connection closed without an answer.")
            });
            assert!(
                s.data
                    .proposal_operations
                    .finish(&review.opening, &request, &result)
            );
            assert!(
                opened_mut(s, first)
                    .unwrap()
                    .proposal
                    .card
                    .finish(&request, result)
            );
            assert_eq!(
                blocked(s, opened(s, second).unwrap()),
                Some(ANSWER_UNCONFIRMED),
                "a decline of a retirement speaks of no hire"
            );
            s.close_dialog(second);
            assert!(super::super::open(s, By::Later(second), &id));
            assert!(
                s.window_holds(&Held::Ask(key), first),
                "only the original card can retry an unconfirmed answer"
            );
            assert!(opened(s, second).unwrap().proposal.observer);

            s.close_dialog(second);
            replace(&mut s.data, None, vec![row]);
            assert!(super::super::open(s, By::Later(second), &id));
            assert_eq!(
                opened(s, second).unwrap().held_key(),
                Some(AskKey::at(&WritePlace::Here, &id))
            );
            assert!(!opened(s, second).unwrap().proposal.observer);
        });
    }
}

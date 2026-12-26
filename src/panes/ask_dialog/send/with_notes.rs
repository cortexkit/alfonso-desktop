//! The notes a person wrote on a question's documents go with the answer:
//! one press sends a round for each document, in the question's order, and
//! then the answer. Which notes go, the words and where each receipt leads
//! are core's (`alfonso_core::panes::ask_dialog::notes_with_answer`); this
//! file runs them.
//!
//! The press passes the input gate once, for exactly these rounds and this
//! answer. What it sends is fixed then: the drafts, the answer as it would
//! leave, its photos and the question's revision. The rest belongs to the
//! app and not to the dialog ([`Chains`]), so closing the dialog or moving
//! it to another window loses no answer the person has sent.
//!
//! Each round goes once the one before it was taken, and the answer once all
//! were. A round that isn't taken, one that takes too long, and a question
//! that changed or left its list end the chain with the answer unsent, and
//! the question says so ([`Ended`]). Nothing goes again without a new press.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash as _, Hasher as _};

use alfonso_core::gate::Operation;
use alfonso_core::model::Ask;
use alfonso_core::panes::ask_dialog::answer;
use alfonso_core::panes::ask_dialog::notes_with_answer::{
    self as rules, How, Next, Order, Receipt, Round, Standing,
};
use alfonso_core::panes::review_send::Tone;
use alfonso_core::wire::Op;
use alfonso_core::wire::asks::{PhotoSend, Refused};
use alfonso_core::wire::notes::Waiting;
use rune::{LiveRegion, Tx, WakeKey};
use serde_json::Value;

use super::super::filed::Filed;
use super::super::unsent::each_dialog;
use super::super::{ANSWER, Dialog, Opened, notes_line};
use super::{hand_over, prepared};
use crate::panes::document::notes::with_answer as documents;
use crate::shared_clock;
use crate::shown::Shown;
use crate::source::Data;
use crate::source::reach::WritePlace;
use crate::state::{App, Which, WindowId};

/// Each window's one wake for a round that takes too long. Any number no
/// other wake in the window uses.
const WAKE: WakeKey = WakeKey::new(0x4153_4b4e_4f54_4553);

/// The answers on their way with notes before them, and how the last try
/// ended for those that didn't go, by question.
#[derive(Default)]
pub(in crate::panes::ask_dialog) struct Chains {
    running: HashMap<String, Chain>,
    ended: HashMap<String, Ended>,
}

/// One press on its way: its rounds, then its answer.
struct Chain {
    /// The window it was pressed in.
    window: WindowId,
    /// The question as pressed, and the edition its computer listed it under.
    filed: Filed,
    edition: Option<u64>,
    order: Order,
    /// The computer each document's round was to go to at the press.
    places: HashMap<String, Option<String>>,
    /// How each round ended, by document, until the chain takes it.
    receipts: HashMap<String, Receipt>,
    /// What the press took along, which the question goes on naming.
    going: Waiting,
    /// The answer as it leaves once every round is taken.
    answer: PhotoSend,
    /// Every round was taken and the answer is on its way.
    answering: bool,
}

impl Chain {
    /// Whether the question still stands as it was pressed, on the same
    /// computer and link.
    fn holds(&self, data: &Data) -> bool {
        self.filed.arrived(data) && self.filed.edition(data) == self.edition
    }
}

/// How a try ended that left its answer unsent.
struct Ended {
    standing: Standing,
    /// The opening of the dialog that says so ([`Opened::serial`]); none
    /// while no dialog showed the question since. It ends with that opening.
    opening: Option<u64>,
    /// The question's notes then, by their edit revisions: an answer goes
    /// without them only while they are still these.
    notes: Vec<(String, Option<u64>)>,
    /// Why the answer didn't go, for a dialog opened since.
    reason: Option<String>,
}

fn chains(s: &App) -> &Chains {
    &s.panes.ask_dialog.with_notes
}

fn asked<'a>(s: &'a App, id: &str) -> Option<&'a Ask> {
    s.model.asks.iter().find(|ask| ask.id == id)
}

/// Whether an answer to question `id` is on its way with notes before it.
pub(in crate::panes::ask_dialog) fn running(s: &App, id: &str) -> bool {
    chains(s).running.contains_key(id)
}

/// The question's notes as they are now, by their edit revisions.
fn revisions(s: &App, ask: &Ask) -> Vec<(String, Option<u64>)> {
    rules::keys(ask)
        .into_iter()
        .map(|key| {
            let revision = s.drafts.notes_revision(&key);
            (key, revision)
        })
        .collect()
}

/// How the last try to answer `ask` stands, as the dialog opened as
/// `opening` shows it.
fn standing<'a>(s: &'a App, ask: &Ask, opening: Option<u64>) -> Option<&'a Standing> {
    let ended = chains(s).ended.get(&ask.id)?;
    let here = ended.opening.is_none() || opening.is_none() || ended.opening == opening;
    let same = !ended.standing.leaves_notes() || ended.notes == revisions(s, ask);
    (here && same).then_some(&ended.standing)
}

/// The notes that go with an answer to `ask`: those the press on its way
/// took, or those the next press would take.
pub(in crate::panes::ask_dialog) fn going(s: &App, ask: &Ask) -> Waiting {
    if let Some(chain) = chains(s).running.get(&ask.id) {
        return chain.going;
    }
    if standing(s, ask, None).is_some_and(Standing::leaves_notes) {
        return Waiting::default();
    }
    unsent(s, ask)
}

/// What of the question's notes could be sent now.
fn unsent(s: &App, ask: &Ask) -> Waiting {
    rules::together(
        rules::keys(ask)
            .iter()
            .map(|key| rules::ready(s.drafts.notes(key))),
    )
}

/// What the question says of the last try in the dialog `opened`.
pub(in crate::panes::ask_dialog) struct Said {
    pub(in crate::panes::ask_dialog) words: String,
    pub(in crate::panes::ask_dialog) tone: Tone,
    /// Answering without the notes is offered under the words.
    pub(in crate::panes::ask_dialog) offers_without: bool,
}

/// What `ask` says of the last try in the dialog `opened`; none while a try
/// is on its way, or when there is nothing to say.
pub(in crate::panes::ask_dialog) fn said(s: &App, ask: &Ask, opened: &Opened) -> Option<Said> {
    if running(s, &ask.id) {
        return None;
    }
    let standing = standing(s, ask, Some(opened.serial))?;
    let unsent = unsent(s, ask);
    Some(Said {
        words: standing.words(unsent)?,
        tone: standing.tone(),
        offers_without: standing.offers_without(unsent),
    })
}

/// A number for the notes an answer to question `id` would take along: none
/// when it takes none. It changes with every edit of them, with a round of
/// theirs that starts or ends, and with where they would go, so a press
/// drawn or held for others does nothing.
pub(super) fn digest(s: &App, id: &str) -> Option<u64> {
    let ask = asked(s, id)?;
    if rules::items(going(s, ask)) == 0 {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    for (key, revision) in revisions(s, ask) {
        let place = s
            .drafts
            .notes(&key)
            .map(|notes| documents::place(s, &key, notes));
        (documents::out(s, &key), place, revision, key).hash(&mut hasher);
    }
    Some(hasher.finish())
}

/// What one press would send before its answer.
pub(super) struct Plan {
    rounds: Vec<Round>,
    filed: Option<(Filed, Option<u64>)>,
}

impl Plan {
    /// The notes that would go with an answer sent from the window `which`
    /// now. Nothing is committed yet.
    pub(super) fn of(s: &App, which: impl Which) -> Self {
        let none = Self {
            rounds: Vec::new(),
            filed: None,
        };
        let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
            return none;
        };
        let Some(ask) = asked(s, &opened.id) else {
            return none;
        };
        if rules::items(going(s, ask)) == 0 {
            return none;
        }
        Self {
            rounds: rules::keys(ask)
                .iter()
                .flat_map(|key| rules::rounds(key, s.drafts.notes(key), documents::out(s, key)))
                .collect(),
            filed: Filed::of(s, opened).map(|filed| {
                let edition = filed.edition(&s.data);
                (filed, edition)
            }),
        }
    }

    /// Whether any notes go.
    pub(super) fn goes(&self) -> bool {
        !self.rounds.is_empty()
    }

    /// The operation the press authorises: `answer`, with the rounds before
    /// it when there are any.
    pub(super) fn operation(&self, answer: Operation) -> Operation {
        rules::operation(answer, &self.rounds)
    }
}

/// Starts what a press in the window `tx` runs in authorised, just after it
/// passed the gate: commits every round of `plan`, and takes the answer to
/// question `id` as `params` say it, which leaves once they are all taken.
pub(super) fn start(s: &mut App, tx: &mut Tx, id: &str, plan: Plan, params: Value) {
    let window = s.windows.id_of(tx.window_key());
    let Some((filed, edition)) = plan.filed else {
        return;
    };
    let Some(answer) = prepared(s, window, id, Some(ANSWER), Op::CoreAskAnswer, params) else {
        return;
    };
    let mut places = HashMap::new();
    for round in &plan.rounds {
        documents::hold(s, &round.key);
        if let Some(notes) = s.drafts.notes(&round.key) {
            let place = documents::place(s, &round.key, notes);
            places.insert(round.key.clone(), place.fingerprint().map(str::to_owned));
        }
        if round.how == How::Fresh {
            documents::freeze(s, window, &round.key);
        }
    }
    let chains = &mut s.panes.ask_dialog.with_notes;
    chains.ended.remove(id);
    chains.running.insert(
        id.to_owned(),
        Chain {
            window,
            filed,
            edition,
            going: rules::together(plan.rounds.iter().map(|round| round.carries)),
            order: Order::new(plan.rounds),
            places,
            receipts: HashMap::new(),
            answer,
            answering: false,
        },
    );
    each_dialog(s, id, |opened| {
        opened.exchange.start(true);
        *opened.changed.get_mut() = None;
    });
    advance(s, window, id, tx);
}

/// A dialog opened on a question whose answer is on its way shows it so.
pub(in crate::panes::ask_dialog) fn resume(s: &App, opened: &mut Opened) {
    let Some(chain) = chains(s).running.get(&opened.id) else {
        return;
    };
    opened.exchange.start(true);
    if chain.answering {
        opened.answering = chain.edition;
    }
}

/// The person chose to answer question `id` without its notes. Sends
/// nothing.
pub(in crate::panes::ask_dialog) fn leave_notes(s: &mut App, id: &str) {
    let Some(notes) = asked(s, id).map(|ask| revisions(s, ask)) else {
        return;
    };
    if let Some(ended) = s.panes.ask_dialog.with_notes.ended.get_mut(id)
        && ended.standing == Standing::NotYet
    {
        ended.standing = Standing::Without;
        ended.notes = notes;
    }
}

/// A round of the document under `key` ended as `receipt` says, whoever sent
/// it.
pub(crate) fn round_ended(s: &mut App, key: &str, receipt: Receipt) {
    if chains(s).running.is_empty() && chains(s).ended.is_empty() {
        return;
    }
    let waits: Vec<String> = chains(s)
        .running
        .iter()
        .filter(|(_, chain)| chain.order.left().any(|round| round.key == key))
        .map(|(id, _)| id.clone())
        .collect();
    let went = receipt == Receipt::Went;
    for id in waits {
        let chains = Shown::quiet(&mut s.panes.ask_dialog);
        if let Some(chain) = chains.with_notes.running.get_mut(&id) {
            chain.receipts.insert(key.to_owned(), receipt.clone());
        }
    }
    if !went {
        return;
    }
    // Notes given up as too late can still have been taken: the question
    // then says that they are sent.
    let sent: Vec<String> = chains(s)
        .ended
        .iter()
        .filter(|(_, ended)| ended.standing == Standing::NotYet)
        .filter(|(id, _)| {
            asked(s, id).is_some_and(|ask| {
                rules::keys(ask).iter().any(|held| held == key) && rules::items(unsent(s, ask)) == 0
            })
        })
        .map(|(id, _)| id.clone())
        .collect();
    for id in sent {
        if let Some(ended) = s.panes.ask_dialog.with_notes.ended.get_mut(&id) {
            ended.standing = Standing::NotesSent;
        }
    }
}

/// An answer to question `id`, or its dismissal, ended as `result` says.
/// Called before the reply reaches the dialog.
pub(super) fn answered<T>(s: &mut App, id: &str, result: &Result<T, Refused>) {
    if !running(s, id) && !chains(s).ended.contains_key(id) {
        return;
    }
    let ours = chains(s)
        .running
        .get(id)
        .is_some_and(|chain| chain.answering);
    match result {
        Err(refused) if !refused.closed => {
            if ours {
                let reason = refused.reason.clone();
                let standing = if refused.maybe_sent {
                    Standing::NotesWent
                } else {
                    Standing::NotesSent
                };
                stop(s, id, Some((standing, Some(reason))));
            }
        }
        // The question is over.
        _ => {
            stop(s, id, None);
            s.panes.ask_dialog.with_notes.ended.remove(id);
        }
    }
}

/// At each frame: takes every chain as far as it goes, ends what no dialog
/// shows any more, and wakes the window for a round that takes too long. A
/// window a script drives sends nothing. Returns whether anything drawn
/// changed.
pub(super) fn poll(s: &mut App, here: WindowId, tx: &mut Tx) -> bool {
    if chains(s).running.is_empty() && chains(s).ended.is_empty() {
        return false;
    }
    if s.windows.get(here).gate.looks_only() {
        return false;
    }
    let ids: Vec<String> = chains(s).running.keys().cloned().collect();
    let mut changed = false;
    for id in ids {
        changed |= advance(s, here, &id, tx);
    }
    changed |= follow_openings(s);
    let next = chains(s)
        .running
        .values()
        .filter(|chain| !chain.answering)
        .filter_map(|chain| chain.order.until())
        .fold(f64::INFINITY, f64::min);
    tx.wake_at_key(WAKE, shared_clock::now(s, tx).wake(next));
    changed
}

/// The serial of the open dialog that shows question `id`, in any window,
/// covered by another dialog or not.
fn opening(s: &App, id: &str) -> Option<u64> {
    s.windows.iter().find_map(|window| {
        window
            .dialog
            .iter()
            .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
            .find_map(|dialog| match dialog {
                Dialog::Ask(opened) if opened.id == id => Some(opened.serial),
                _ => None,
            })
    })
}

/// Has the first dialog opened on a question say how its try ended, and
/// forgets that once the dialog that said it is gone or the question left
/// every list.
fn follow_openings(s: &mut App) -> bool {
    let seen: Vec<(String, Option<u64>)> = chains(s)
        .ended
        .iter()
        .map(|(id, ended)| (id.clone(), ended.opening))
        .collect();
    let mut changed = false;
    for (id, said_in) in seen {
        let open = opening(s, &id);
        match (said_in, open) {
            (Some(was), Some(now)) if was == now => {}
            (Some(_), _) => {
                s.panes.ask_dialog.with_notes.ended.remove(&id);
                changed = true;
            }
            (None, None) => {
                if asked(s, &id).is_none() {
                    s.panes.ask_dialog.with_notes.ended.remove(&id);
                }
            }
            (None, Some(now)) => {
                let mut reason = None;
                if let Some(ended) = s.panes.ask_dialog.with_notes.ended.get_mut(&id) {
                    ended.opening = Some(now);
                    reason = ended.reason.take();
                }
                each_dialog(s, &id, |opened| {
                    if opened.exchange.failure.is_none() {
                        opened.exchange.failure = reason.clone();
                    }
                });
                changed = true;
            }
        }
    }
    changed
}

/// Takes the chain of question `id` as far as it goes now, sending from the
/// window it was pressed in, or from `here` once that one is closed. Returns
/// whether anything drawn changed.
fn advance(s: &mut App, here: WindowId, id: &str, tx: &mut Tx) -> bool {
    let now = shared_clock::now(s, tx).seconds();
    let mut changed = false;
    loop {
        let Some(chain) = chains(s).running.get(id).filter(|chain| !chain.answering) else {
            return changed;
        };
        let which = if s.windows.find(chain.window).is_some() {
            chain.window
        } else {
            here
        };
        let stands = chain.holds(&s.data);
        let round = chain.order.current().cloned();
        let started = round.as_ref().filter(|_| chain.order.started());
        // A round that is no longer out and left no receipt sent nothing.
        let nothing_out = started.is_some_and(|round| !documents::out(s, &round.key));
        let state = Shown::quiet(&mut s.panes.ask_dialog);
        let Some(chain) = state.with_notes.running.get_mut(id) else {
            return changed;
        };
        let receipt = started
            .and_then(|round| chain.receipts.remove(&round.key))
            .or(nothing_out.then_some(Receipt::NotYet));
        let next = match chain.order.next(receipt, now) {
            Next::Wait if stands => return changed,
            Next::Start(round) if stands => {
                let round = round.clone();
                chain.order.start(now);
                let place = chain.places.get(&round.key).cloned().flatten();
                begin(s, which, &round, place);
                changed = true;
                continue;
            }
            Next::Answer if stands => None,
            // The question changed or left, or its computer did.
            Next::Wait | Next::Start(_) => Some((Standing::NotYet, None)),
            Next::Answer => {
                let revised = s.data.asks.edition_of(id) != chain.edition;
                let lost = (!revised).then(|| answer::NO_LINK_KEPT.to_owned());
                Some((Standing::NotesSent, lost))
            }
            Next::Stop(standing) => Some((standing, None)),
        };
        match next {
            None => send_answer(s, id),
            Some(ended) => {
                stop(s, id, Some(ended));
                tell(s, id, tx);
            }
        }
        return true;
    }
}

/// Starts `round`, which was to go to the computer `place` at the press, or
/// begins to wait for one already out. What can't go leaves nothing out,
/// which [`advance`] takes for a round that wasn't sent.
fn begin(s: &mut App, which: WindowId, round: &Round, place: Option<String>) {
    let key = &round.key;
    if round.how == How::Running {
        return;
    }
    let now = s
        .drafts
        .notes(key)
        .map(|notes| documents::place(s, key, notes));
    let same = now.is_some_and(|now| {
        !matches!(now, WritePlace::Waiting(_)) && now.fingerprint() == place.as_deref()
    });
    if !same {
        return;
    }
    if let How::Rest(picked) = &round.how
        && !documents::freeze_picked(s, which, key, picked)
    {
        return;
    }
    documents::start(s, which, key, round.carries);
}

/// Every round was taken: the answer leaves, as an answer without notes
/// does.
fn send_answer(s: &mut App, id: &str) {
    let edition = s.data.asks.edition_of(id);
    let Some(chain) = s.panes.ask_dialog.with_notes.running.get_mut(id) else {
        return;
    };
    chain.answering = true;
    let send = chain.answer.clone();
    each_dialog(s, id, |opened| opened.answering = edition);
    hand_over(s, id, edition, Some(ANSWER), send);
}

/// Ends the chain of question `id`: its documents' own Send works again and
/// the drafts of the rounds that never left go back to editing. `ended` is
/// how the question then stands, with why the answer didn't go; none when
/// the question is over.
fn stop(s: &mut App, id: &str, ended: Option<(Standing, Option<String>)>) {
    let Some(chain) = s.panes.ask_dialog.with_notes.running.remove(id) else {
        return;
    };
    let window = if s.windows.find(chain.window).is_some() {
        chain.window
    } else {
        s.windows.first_id()
    };
    let mut started = chain.order.started();
    for round in chain.order.left() {
        // Only the first can have started.
        if std::mem::take(&mut started) {
            if round.how != How::Running {
                documents::give_up(s, window, &round.key);
            }
        } else if round.how == How::Fresh {
            documents::thaw(s, window, &round.key);
        }
    }
    let keys: HashSet<&String> = chain.places.keys().collect();
    for key in keys {
        documents::let_go(s, key);
    }
    let Some((standing, reason)) = ended else {
        return;
    };
    if !chain.answering {
        // An answer's own reply settles the dialog itself.
        each_dialog(s, id, |opened| {
            opened.answering = None;
            opened.exchange.sending = false;
            if reason.is_some() {
                opened.exchange.failure.clone_from(&reason);
            }
        });
    }
    stands(s, id, standing);
    if let Some(ended) = s.panes.ask_dialog.with_notes.ended.get_mut(id)
        && ended.opening.is_none()
    {
        ended.reason = reason;
    }
}

/// Records that the last try to answer question `id` stands as `standing`,
/// for the dialog that shows it now or the next one that does.
pub(in crate::panes::ask_dialog) fn stands(s: &mut App, id: &str, standing: Standing) {
    let Some(notes) = asked(s, id).map(|ask| revisions(s, ask)) else {
        return;
    };
    let opening = opening(s, id);
    s.panes.ask_dialog.with_notes.ended.insert(
        id.to_owned(),
        Ended {
            standing,
            opening,
            notes,
            reason: None,
        },
    );
}

/// Shows and says how the try the person just made ended, in the window
/// that has the question in front.
fn tell(s: &App, id: &str, tx: &mut Tx) {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    if opened.id != id {
        return;
    }
    if let Some(Said { words, .. }) = asked(s, id).and_then(|ask| said(s, ask, opened)) {
        tx.announce(words, LiveRegion::Polite);
        tx.instant();
        tx.scroll_into_view(notes_line::LINE);
    }
}

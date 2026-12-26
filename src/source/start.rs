//! What the start page reads (`crate::panes::start`): which models a chat can
//! use on each harness New Fonso offers, by the very request New Fonso sends.
//! What it shows of the vault and of the workspaces comes from their own
//! readers, which the page asks to run while it is in sight.
//!
//! The lists are read when the page comes into sight and when a sign-in comes
//! or goes. A sign-in just made takes a moment to reach the service that
//! routes models, so while a plan is there and no model is, the lists are read
//! again on a pace, and an empty answer counts only once it has come a few
//! times. Once a model is there nothing more is read.

use std::time::Duration;

use alfonso_core::model::Place;
use alfonso_core::panes::start::{self as rules, Models};
use alfonso_core::wire::connectors::Connector;
use alfonso_core::wire::hire::HARNESSES;
use alfonso_core::wire::outbox;
use rune::Tx;

use super::agent_dialogs::details::connected;
use super::agent_dialogs::hire::{self as calls, Answer, Call, Choices, Reply};
use crate::dialog::hire::faces::Faces;
use crate::shown::{Shown, ShownBy};
use crate::state::App;

/// How soon the lists are read again while a new sign-in may still be on its
/// way to them.
const SOON: Duration = Duration::from_secs(2);
/// How soon after that, while a plan is there and still no model.
const LATER: Duration = Duration::from_secs(10);
/// How many rounds of empty lists in a row say that there is no model.
const SETTLED: u8 = 3;

#[derive(Default)]
struct List {
    out: bool,
    answer: Option<Result<Choices, String>>,
}

pub(crate) struct Held {
    /// Names this page's reads among the replies the dialogs share.
    opening: String,
    lists: [List; HARNESSES.len()],
    /// The vault's AI sign-ins and keys the lists were last read for, by id
    /// and incarnation; none before the first read.
    plans: Option<Vec<(String, String)>>,
    /// How many rounds have answered since those changed.
    rounds: u8,
    due_at: Option<f64>,
    in_sight: bool,
    /// Whether there are Fonsos and all are archived, as the last poll found.
    /// The page works it out from the places themselves; a change here only
    /// has what drew the old answer built again.
    all_archived: bool,
    /// A Fonso just hired that the list of Fonsos doesn't hold yet.
    pub(crate) hired: Option<String>,
    /// The two choices' creatures.
    pub(crate) faces: Faces,
}

impl Default for Held {
    fn default() -> Self {
        Self {
            opening: outbox::new_id(),
            lists: Default::default(),
            plans: None,
            rounds: 0,
            due_at: None,
            in_sight: false,
            all_archived: false,
            hired: None,
            faces: Faces::default(),
        }
    }
}

impl Held {
    fn any(&self) -> bool {
        self.lists
            .iter()
            .any(|list| matches!(&list.answer, Some(Ok(choices)) if !choices.models.is_empty()))
    }

    /// What Routing said for each harness, in New Fonso's order. While a new
    /// sign-in may still be on its way there, an answer without models reads
    /// as none yet.
    pub(crate) fn models(&self) -> Vec<Models> {
        let settling =
            self.rounds < SETTLED && self.plans.as_ref().is_some_and(|plans| !plans.is_empty());
        self.lists
            .iter()
            .map(|list| match &list.answer {
                Some(Ok(choices)) if !choices.models.is_empty() => Models::Listed { any: true },
                _ if settling => Models::Reading,
                None => Models::Reading,
                Some(Ok(_)) => Models::Listed { any: false },
                Some(Err(why)) => Models::Failed(why.clone()),
            })
            .collect()
    }

    /// The list for harness `at`, for New Fonso to open with.
    pub(crate) fn choices(&self, at: usize) -> Option<Choices> {
        self.lists.get(at)?.answer.as_ref()?.as_ref().ok().cloned()
    }

    /// The answers a picture or a test shows, with nothing left to read.
    pub(crate) fn answer_all(&mut self, lists: [Option<Result<Choices, String>>; 3]) {
        self.lists = lists.map(|answer| List { out: false, answer });
        self.rounds = SETTLED;
    }
}

/// The vault's AI sign-ins and keys, by what tells one saving from the next.
fn plans(rows: &[Connector]) -> Vec<(String, String)> {
    rows.iter()
        .filter(|row| rules::has_plan(Some(std::slice::from_ref(*row))) == Some(true))
        .map(|row| (row.id.clone(), row.incarnation.clone()))
        .collect()
}

/// Whether `reply` answers one of the page's own reads.
pub(crate) fn owns(s: &App, reply: &Reply) -> bool {
    Shown::peek(&s.data.start).opening == reply.opening
}

/// Takes the answer to one of the page's reads. Returns whether the page may
/// draw something new.
pub(crate) fn answered(s: &mut App, reply: Reply) -> bool {
    let Answer::Models(harness, result) = reply.answer else {
        return false;
    };
    let Some(at) = HARNESSES.iter().position(|one| *one == harness) else {
        return false;
    };
    Shown::apply(&mut s.data.start, |held| {
        let list = &mut held.lists[at];
        list.out = false;
        list.answer = Some(result);
        if held.lists.iter().all(|list| !list.out) {
            held.rounds = held.rounds.saturating_add(1);
        }
        true
    });
    true
}

/// Notes that `agent` was hired: the views are back for it at once, though
/// the list of Fonsos names it only later.
pub(crate) fn hired(s: &mut App, agent: &str) {
    if !s.data.fleet.agents.contains_key(agent) {
        s.data.start.hired = Some(agent.to_owned());
    }
}

/// Sends the reads that are due while the page is in sight. Returns whether
/// the page may draw something new.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(agent) = &Shown::peek(&s.data.start).hired
        && s.data.fleet.agents.contains_key(agent)
    {
        s.data.start.hired = None;
        changed = true;
    }
    let fleet = Shown::peek(&s.data.fleet);
    let places = &ShownBy::peek(&s.data.places).by_agent;
    let all_archived = !fleet.agents.is_empty()
        && fleet
            .agents
            .keys()
            .all(|agent| places.get(agent).is_some_and(Place::is_archived));
    if all_archived != Shown::peek(&s.data.start).all_archived {
        s.data.start.all_archived = all_archived;
        changed = true;
    }
    if !crate::panes::start::in_sight(s) {
        let held = Shown::peek(&s.data.start);
        if held.in_sight {
            let held = Shown::quiet(&mut s.data.start);
            held.in_sight = false;
            held.due_at = None;
        }
        return changed;
    }
    let scale = s.creatures.drawn_scale();
    let wake = s.poll_waker();
    Shown::apply(&mut s.data.start, |held| {
        changed |= held.faces.refresh(scale, wake);
        changed
    });
    if !connected(s) {
        return changed;
    }
    let now = crate::shared_clock::now(s, tx).seconds();
    let read = Shown::peek(&s.panes.sign_ins).vault.rows().map(plans);
    let held = Shown::peek(&s.data.start);
    let arrived = !held.in_sight;
    let moved = read.is_some() && read != held.plans;
    if arrived || moved {
        Shown::apply(&mut s.data.start, |held| {
            held.in_sight = true;
            held.due_at = Some(now);
            if moved {
                held.plans = read;
                held.rounds = 0;
            }
            moved
        });
        changed |= moved;
    }
    let held = Shown::quiet(&mut s.data.start);
    if held.lists.iter().any(|list| list.out) {
        return changed;
    }
    if held.due_at.is_none() && !held.any() && held.plans.as_ref().is_some_and(|p| !p.is_empty()) {
        let wait = if held.rounds < SETTLED { SOON } else { LATER };
        held.due_at = Some(now + wait.as_secs_f64());
        tx.wake_after(wait);
    }
    if held.due_at.is_none_or(|due| due > now) {
        return changed;
    }
    held.due_at = None;
    let opening = held.opening.clone();
    for list in &mut held.lists {
        list.out = true;
    }
    let window = s.windows.first_id();
    for harness in HARNESSES {
        calls::send(s, window, Call::Models(harness.into()), opening.clone());
    }
    changed
}

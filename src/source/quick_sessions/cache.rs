//! Which model steps a quick session's Cache pane may show as its own.
//!
//! Spending Tracker stores a session's model steps by harness and session id
//! alone, and gives the two OpenCode harnesses one name. So before anything
//! is asked, the pair must be the session's alone on its computer: no other
//! row of that computer's list, no other quick session's chat the app holds
//! and no Alfonso living there may have it, or may turn out to. Which other
//! sessions there are is known only from the computer's whole list, so the
//! first time that list has been read whole since the visit began settles,
//! once, whether the visit keeps its Cache panes ([`settle`]). A pane kept
//! stays for the visit; its steps are read and shown only while all of this
//! still holds ([`their_own`]).
//!
//! Only sessions hosted by the runner whose steps Spending Tracker reads
//! from the harness's own files have any stored. Model Runner's have none.

use std::collections::{BTreeMap, BTreeSet};

use alfonso_core::panes::quick_sessions::{ConsumerId, OwnerKey, ScopeStatus, Sessions};
use alfonso_core::wire::bindings::{BindingState, Computer};
use alfonso_core::wire::quick_chat::{QuickChatKey, listed_computer, listed_session};
use alfonso_core::wire::steps::history::Session;
use alfonso_core::wire::transcript::Key;

use super::adapter::On;
use super::area::visit::CachePanes;
use super::chats::ShownChat;
use super::{App, ShownBy, area, proof};

/// The runner whose sessions' steps are stored, and the harnesses of those
/// sessions as Spending Tracker names them.
const RUNNER: &str = "thalamus-harness";
const HARNESSES: [&str; 7] = [
    "claude-code",
    "codex",
    "gemini",
    "kimi",
    "omp",
    "opencode",
    "pi",
];

/// What Spending Tracker stores the model steps of `chat` under, if it
/// stores any.
pub(super) fn stored_as(chat: &QuickChatKey) -> Option<Session> {
    (chat.runner() == RUNNER)
        .then(|| Session::for_chat(chat.harness(), chat.session()))
        .flatten()
        .filter(|stored| HARNESSES.contains(&stored.harness.as_str()))
}

/// Whether the steps of the session `(harness, session)` would be stored
/// where `stored`'s are.
fn same_steps(harness: &str, session: &str, stored: &Session) -> bool {
    session == stored.session && Session::for_chat(harness, session).as_ref() == Some(stored)
}

/// A visit whose Cache panes aren't settled yet.
struct Undecided {
    visit: u64,
    shown: ShownChat,
    /// The visit began as the session was made, its row known from the
    /// answer that made it and perhaps from no list page yet.
    made_here: bool,
}

/// What the pass saw of the computers' lists for the Cache panes, looked at
/// between every two changes to them: what was so for an instant counts.
#[derive(Default)]
pub(super) struct Lists {
    /// The computers whose whole list was read under the watch they are
    /// read under now.
    whole: BTreeSet<OwnerKey>,
    undecided: Vec<Undecided>,
    /// The visits whose computer's list was read whole, each with whether
    /// the list leaves its session's steps to that session alone.
    decided: Vec<(Undecided, bool)>,
    /// The sessions with a Cache pane that stays.
    kept: Vec<ShownChat>,
    /// Those of them whose steps another row could own at some look since
    /// the last pass.
    doubted: BTreeSet<QuickChatKey>,
}

impl Lists {
    /// Starts watching for `visits`, over the hold on each computer's list.
    pub(super) fn watch(
        &mut self,
        engine: &Sessions,
        holds: &BTreeMap<OwnerKey, ConsumerId>,
        visits: Watched,
    ) {
        self.undecided = visits.undecided;
        self.kept = visits.kept;
        self.look(engine, holds);
    }

    /// Looks again, after a change to the lists.
    pub(super) fn look(&mut self, engine: &Sessions, holds: &BTreeMap<OwnerKey, ConsumerId>) {
        let status = |owner: &OwnerKey| holds.get(owner).and_then(|hold| engine.status(*hold));
        self.whole.retain(|owner| {
            // A later read of the list that fails takes back nothing the
            // whole one said. A new watch does: it says nothing of what
            // changed before it.
            matches!(
                status(owner),
                Some(ScopeStatus::Complete | ScopeStatus::IncompleteOrFailed)
            )
        });
        for owner in holds.keys() {
            if status(owner) == Some(ScopeStatus::Complete) && !self.whole.contains(owner) {
                self.whole.insert(owner.clone());
            }
        }
        for visit in std::mem::take(&mut self.undecided) {
            let owner = &visit.shown.row.owner;
            let hold = holds.get(owner);
            if let Some(hold) = hold.filter(|_| status(owner) == Some(ScopeStatus::Complete)) {
                // The whole list and the row that came with the session just
                // made are all the rows there are.
                let known = proof::listed(engine, &visit.shown)
                    || visit.made_here && proof::named(engine, &visit.shown);
                let alone = known && !listed_twice(engine, *hold, &visit.shown);
                self.decided.push((visit, alone));
            } else {
                self.undecided.push(visit);
            }
        }
        for shown in &self.kept {
            if let Some(hold) = holds.get(&shown.row.owner)
                && listed_twice(engine, *hold, shown)
            {
                self.doubted.insert(shown.chat.clone());
            }
        }
    }

    /// The sessions doubted since this was last asked.
    pub(super) fn take_doubted(&mut self) -> BTreeSet<QuickChatKey> {
        std::mem::take(&mut self.doubted)
    }
}

/// Whether the list `hold` holds has another row than `shown`'s whose steps
/// would be stored where its are, whichever runner hosts that session.
fn listed_twice(engine: &Sessions, hold: ConsumerId, shown: &ShownChat) -> bool {
    stored_as(&shown.chat).is_none_or(|stored| {
        engine
            .projection(hold)
            .any(|row| row.id != shown.row.id && same_steps(&row.harness, &row.session, &stored))
    })
}

/// The visits [`Lists`] looks for.
pub(super) struct Watched {
    undecided: Vec<Undecided>,
    kept: Vec<ShownChat>,
}

/// Every visit some window shows or goes back to whose Cache panes aren't
/// settled, or stay.
pub(super) fn watched(s: &App) -> Watched {
    let mut watched = Watched {
        undecided: Vec::new(),
        kept: Vec::new(),
    };
    for visit in s
        .windows
        .ids()
        .into_iter()
        .flat_map(|window| area::visits(s, window))
    {
        match visit.cache() {
            CachePanes::LeftOut => {}
            CachePanes::Undecided => watched.undecided.push(Undecided {
                visit: visit.serial(),
                shown: visit.shown.clone(),
                made_here: visit.made_here,
            }),
            CachePanes::Kept => watched.kept.push(visit.shown.clone()),
        }
    }
    watched
}

/// Settles the visits whose computer's list was read whole in this pass.
/// Returns whether a window may draw something else.
pub(super) fn settle(s: &mut App) -> bool {
    let decided = std::mem::take(&mut s.data.quick_sessions.lists.decided);
    decided.into_iter().fold(false, |changed, (visit, alone)| {
        let keeps = alone && !known_elsewhere(s, &visit.shown);
        area::settle_cache(s, visit.visit, keeps) | changed
    })
}

/// The sessions with a Cache pane that stays whose stored steps are surely
/// their own now: the row is proved, the computer's whole list was read under
/// the watch it has now, and nothing the app knows of could own them too.
pub(super) fn their_own(s: &App) -> BTreeSet<QuickChatKey> {
    let host = &s.data.quick_sessions;
    let mut own = BTreeSet::new();
    for visit in s
        .windows
        .ids()
        .into_iter()
        .flat_map(|window| area::visits(s, window))
        .filter(|visit| visit.cache() == CachePanes::Kept)
    {
        let shown = &visit.shown;
        let hold = host.holds.get(&shown.row.owner);
        if !own.contains(&shown.chat)
            && host.lists.whole.contains(&shown.row.owner)
            && hold.is_some_and(|hold| !listed_twice(&host.engine, *hold, shown))
            && proof::proved(s, shown)
            && !known_elsewhere(s, shown)
        {
            own.insert(shown.chat.clone());
        }
    }
    own
}

/// Whether the steps stored for `shown`'s session could be those of another
/// chat the app knows of on that computer that its list doesn't name: a
/// quick session's it holds a copy of, or an Alfonso's living there.
fn known_elsewhere(s: &App, shown: &ShownChat) -> bool {
    let Some(stored) = stored_as(&shown.chat) else {
        return true;
    };
    let own = shown.chat.listed();
    let there = |chat: &Key| listed_computer(chat) == Some(shown.chat.computer());
    // Another one whose harness goes by the same name where the steps are stored.
    s.data
        .held_chat_lists()
        .filter(|chat| **chat != own && there(chat))
        .any(|chat| same_steps(&chat.0, listed_session(chat), &stored))
        || known_beside(s, shown, &stored)
        || lives_there(s, &shown.row.owner, &stored)
}

/// Whether another program's session on that computer has the same names. Its
/// list goes by the same name as this one's, so only the whole key tells it.
fn known_beside(s: &App, shown: &ShownChat, stored: &Session) -> bool {
    let mut others = s.data.quick_sessions.chats.shown();
    others.any(|chat| {
        *chat != shown.chat
            && chat.computer() == shown.chat.computer()
            && same_steps(chat.harness(), chat.session(), stored)
    })
}

/// Whether an Alfonso living on computer `owner` has the session `stored`,
/// or may: one whose session there isn't known yet could be in that very
/// one. What is known of an Alfonso doesn't say which runner hosts it, so
/// even one in the very session `stored` names counts as another. One known
/// to live where no steps are stored, or to have no session, doesn't.
fn lives_there(s: &App, owner: &OwnerKey, stored: &Session) -> bool {
    let data = &s.data;
    let Some(on) = data.quick_sessions.owners.on(owner) else {
        return true;
    };
    let is_it = |harness: &str, session: &str| same_steps(harness, session, stored);
    let bindings = ShownBy::peek(&data.bindings);
    let residences = ShownBy::peek(&data.residences);
    let places = ShownBy::peek(&data.places);
    if on == On::Here && !residences.read {
        return true;
    }
    let elsewhere = data.read_elsewhere();
    let listed = ShownBy::peek(&s.model).agents.iter().map(|agent| &agent.id);
    let agents: BTreeSet<&String> = residences
        .rows
        .keys()
        .chain(elsewhere.keys())
        .chain(listed)
        .collect();
    agents.into_iter().any(|agent| {
        let binding = bindings.binding(agent);
        if let BindingState::Waiting { fingerprint } = binding {
            return on == On::Paired(fingerprint);
        }
        if let BindingState::Bound(binding) = binding
            && let Computer::Paired { fingerprint, .. } = &binding.computer
        {
            return on == On::Paired(fingerprint)
                && data
                    .sessions
                    .head_of(agent)
                    .is_none_or(|(harness, session)| is_it(&harness, &session));
        }
        let place = places.by_agent.get(agent);
        if let Some(place) = place.filter(|place| place.status == "held_elsewhere") {
            // Read from this computer for want of a link to its own.
            return match place.holder_box.as_deref() {
                Some(holder) => holder == owner.as_str(),
                None => on != On::Here,
            };
        }
        if on != On::Here || place.is_some_and(|place| place.is_archived()) {
            return false;
        }
        let Some(row) = residences.rows.get(agent) else {
            return true;
        };
        // A row with no residence says the Alfonso has no session.
        row.residence.as_ref().is_some_and(|home| {
            match home.session.as_deref().filter(|id| !id.is_empty()) {
                Some(session) => is_it(&home.harness, session),
                None => true,
            }
        })
    })
}

#[cfg(all(test, tests_in = "source"))]
mod tests;

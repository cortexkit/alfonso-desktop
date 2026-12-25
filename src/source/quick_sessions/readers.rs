//! What the panes beside a quick session's Chat read of it: Magic Context's
//! token breakdown and session row, the context state of each message, and
//! the model steps Spending Tracker stored.
//!
//! Each is one operation on one chat, read while some window has a pane in
//! sight that draws from it ([`Wants`]), however many panes and windows do.
//! It starts when the first such pane comes into sight and when the chat's
//! row is proved again, with one request, and is read once more after each
//! turn that ends ([`turns`]), except the stored steps, which are read once
//! each time a Cache pane comes into sight. Once no pane in sight wants it any more, an
//! answer still on its way is dropped, and the next pane starts it afresh.
//! What was last read stays to be shown until then.
//!
//! Every request goes to the very computer, runner and session the chat's row
//! names, over the chat's own link, and an answer counts only while the chat
//! is still read under the claim the request went out with
//! ([`super::chats::Chats::claims`]). A session that Magic Context says has
//! moved is refused, never followed, and nothing here is shared with the
//! stores an Alfonso's own session is read into: those know a session by
//! less than its whole key.
//!
//! The stored steps know a session by no more than that either. They are
//! asked for only while they are surely this session's own
//! ([`super::cache`]), and forgotten as soon as they might not be.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::time::Instant;

use alfonso_core::views::Component;
use alfonso_core::wire::context::{self, Breakdown, Meta, SessionRef, States};
use alfonso_core::wire::map_states::{self, MapRead, MapRequest, MapStates};
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::steps::history::{self, Loaded};
use alfonso_core::wire::transcript::Transcript;

use super::area::visit::CachePanes;
use super::{App, Live, ShownBy, area, cache};
use crate::panes::cache::quick_wants_older;
use crate::source::reach::QuickReached;

pub(super) mod turns;

/// How the app names `chat`'s session to Magic Context: by all three names
/// its row gave, the runner never guessed.
pub(crate) fn session_of(chat: &QuickChatKey) -> SessionRef {
    SessionRef {
        harness: chat.harness().to_owned(),
        runner: chat.runner().to_owned(),
        session: chat.session().to_owned(),
    }
}

/// What is read for the panes of every quick session.
#[derive(Default)]
pub(crate) struct Readers {
    /// What each chat's panes draw, each chat drawn from on its own.
    readings: ShownBy<QuickChatKey, HashMap<QuickChatKey, Reading>>,
    /// The revision each chat's transcript was last drawn at. The transcripts
    /// themselves are not tracked by what draws them, so a pane that draws
    /// one reads this too ([`super::Host::transcript`]).
    transcripts: ShownBy<QuickChatKey, HashMap<QuickChatKey, u64>>,
    /// The last number given to a request. None is given twice, so an answer
    /// is taken only for the request still waited for.
    requests: u64,
    /// The read of an older page of each chat that is out.
    pub(super) older: HashMap<QuickChatKey, super::chats::OlderRead>,
    /// The chats whose last older page couldn't be read. A context map asks
    /// for one again only once it reads afresh.
    pub(super) older_failed: HashSet<QuickChatKey>,
}

/// What was read of one chat for its panes.
#[derive(Default)]
pub(crate) struct Reading {
    breakdown: Section<Breakdown>,
    meta: Section<Meta>,
    states: MessageStates,
    stored: Stored,
    turns: turns::Turns,
}

impl Reading {
    pub(crate) fn breakdown(&self) -> Option<&Result<Breakdown, String>> {
        self.breakdown.answer.as_ref()
    }

    pub(crate) fn meta(&self) -> Option<&Result<Meta, String>> {
        self.meta.answer.as_ref()
    }

    /// What Magic Context said of the messages of `chat`, this reading's own.
    pub(crate) fn states(&self, chat: &QuickChatKey) -> Option<&MapRead> {
        self.states.read.of(&session_of(chat))
    }

    /// Whether the model steps stored under the chat's harness and session
    /// are surely its own, so that they may be shown.
    pub(crate) fn owns_steps(&self) -> bool {
        self.stored.own
    }

    /// Those steps, or why there are none. None while they are being read.
    pub(crate) fn steps(&self) -> Option<&Result<Loaded, String>> {
        self.stored.steps.answer.as_ref()
    }
}

/// The model steps Spending Tracker stored of a chat.
#[derive(Default)]
struct Stored {
    /// Whether they are surely the chat's own ([`cache::their_own`]).
    own: bool,
    steps: Section<Loaded>,
    /// The request for a page of older steps waited for.
    older_out: Option<u64>,
    /// The claim older steps were last asked for under. Under another one
    /// what was refused or failed is asked for again.
    older_claim: Option<u64>,
}

impl Stored {
    /// Forgets the steps and drops the answer to a request for them that is
    /// out. Returns whether a pane drew any.
    fn drop_steps(&mut self) -> bool {
        self.steps.demand = None;
        self.older_out = None;
        self.steps.answer.take().is_some()
    }

    fn loaded(&mut self) -> Option<&mut Loaded> {
        self.steps.answer.as_mut()?.as_mut().ok()
    }

    /// Drops the answer to a request for older steps that is out. Returns
    /// whether there was one.
    fn drop_older(&mut self) -> bool {
        self.older_out.take().is_some() && self.loaded().is_some_and(Loaded::drop_older_read)
    }
}

/// One section of what Magic Context keeps of a chat.
struct Section<T> {
    /// What it last said, or why there is none. A later failure leaves a good
    /// answer standing.
    answer: Option<Result<T, String>>,
    demand: Option<Demand>,
}

impl<T> Default for Section<T> {
    fn default() -> Self {
        Self {
            answer: None,
            demand: None,
        }
    }
}

/// A section's reading, for as long as a pane in sight draws from it.
struct Demand {
    /// The claim of the chat it reads under.
    claim: u64,
    /// The request waited for.
    out: Option<u64>,
    /// Whether another request is due once that one is answered.
    due: bool,
}

/// The reading of each message's context state, for the maps in sight.
#[derive(Default)]
struct MessageStates {
    read: MapStates,
    demand: Option<StatesDemand>,
}

struct StatesDemand {
    claim: u64,
    out: Option<u64>,
    /// The timer that waits for the next round.
    timer: Option<u64>,
    /// The last answer gave nothing new, so nothing more is asked until a
    /// turn ends or another reading starts.
    ended: bool,
}

/// What the panes in sight draw of one chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Wants {
    breakdown: bool,
    meta: bool,
    states: bool,
    steps: bool,
    /// A Cache pane came near the oldest steps held.
    older_steps: bool,
}

/// What the panes every window has in sight draw, by chat. A pane behind
/// another tab, or beside one zoomed to, draws nothing.
fn wanted(s: &App) -> BTreeMap<QuickChatKey, Wants> {
    let mut wanted: BTreeMap<QuickChatKey, Wants> = BTreeMap::new();
    for window in s.windows.ids() {
        let Some(visit) = area::visit(s, window) else {
            continue;
        };
        let wants = wanted.entry(visit.shown.chat.clone()).or_default();
        for (pane, component) in visit.tree().panes() {
            let map = component == Component::ContextMap;
            let context = component == Component::Context;
            wants.breakdown |= map || context || component == Component::Breakdown;
            wants.meta |= map || context;
            wants.states |= map;
            let cache = component == Component::Cache && visit.cache() == CachePanes::Kept;
            wants.steps |= cache;
            wants.older_steps |= cache && quick_wants_older(s, window, pane);
        }
    }
    wanted
}

impl Readers {
    /// What was read of `chat` for its panes, for a draw to show.
    pub(crate) fn of(&self, chat: &QuickChatKey) -> Option<&Reading> {
        ShownBy::of(&self.readings, chat).get(chat)
    }

    /// Has whatever reads this draw again when `chat`'s transcript changes.
    pub(super) fn follow_transcript(&self, chat: &QuickChatKey) {
        ShownBy::of(&self.transcripts, chat);
    }

    /// Notes where `chat`'s transcript stands, so the panes that drew an
    /// earlier copy of it are drawn again.
    fn transcript_at(&mut self, chat: &QuickChatKey, revision: Option<u64>) {
        ShownBy::apply_key(&mut self.transcripts, chat, |held| match revision {
            Some(revision) => held.insert(chat.clone(), revision) != Some(revision),
            None => held.remove(chat).is_some(),
        });
    }

    /// Lets go of what was read of the chats `kept` doesn't name, which no
    /// window shows or goes back to.
    fn forget_left(&mut self, kept: &HashSet<QuickChatKey>) {
        let left: Vec<QuickChatKey> = ShownBy::peek(&self.readings)
            .keys()
            .chain(ShownBy::peek(&self.transcripts).keys())
            .filter(|chat| !kept.contains(*chat))
            .cloned()
            .collect();
        for chat in left {
            ShownBy::quiet(&mut self.readings).remove(&chat);
            ShownBy::forget(&mut self.readings, &chat);
            ShownBy::quiet(&mut self.transcripts).remove(&chat);
            ShownBy::forget(&mut self.transcripts, &chat);
            self.older_failed.remove(&chat);
        }
    }

    fn reading(&mut self, chat: &QuickChatKey) -> &mut Reading {
        ShownBy::quiet(&mut self.readings)
            .entry(chat.clone())
            .or_default()
    }

    fn next_request(&mut self) -> u64 {
        self.requests += 1;
        self.requests
    }

    /// A number for a read of an older page.
    pub(super) fn older_request(&mut self) -> u64 {
        self.next_request()
    }

    /// Whether the map of `chat` wants its transcript read further back: it
    /// is being read, every message held was, and none is summarized.
    pub(super) fn map_wants_older(&mut self, chat: &QuickChatKey, held: &Transcript) -> bool {
        let session = session_of(chat);
        let failed = self.older_failed.contains(chat);
        let states = &mut self.reading(chat).states;
        !failed
            && states.demand.as_ref().is_some_and(|demand| !demand.ended)
            && states.read.needs_older(&session, held)
    }

    /// Something else could own the steps stored for `chat` since they were
    /// asked for, or the proof of its row went: they are asked for afresh, if
    /// they may be at all.
    pub(super) fn drop_steps(&mut self, chat: &QuickChatKey) {
        ShownBy::apply_key(&mut self.readings, chat, |held| {
            held.get_mut(chat)
                .is_some_and(|reading| reading.stored.drop_steps())
        });
    }

    /// The person asks again for the older steps of `chat` that couldn't be
    /// read. The next poll reads them.
    pub(crate) fn retry_older_steps(&mut self, chat: &QuickChatKey) {
        self.with_steps(chat, |stored| {
            stored.loaded().is_some_and(Loaded::retry_older)
        });
    }

    /// Changes what is held of `chat`'s stored steps, and has the panes that
    /// show it drawn again when `change` says so.
    fn with_steps(&mut self, chat: &QuickChatKey, change: impl FnOnce(&mut Stored) -> bool) {
        ShownBy::apply_key(&mut self.readings, chat, |held| {
            held.get_mut(chat)
                .is_some_and(|reading| change(&mut reading.stored))
        });
    }

    /// Notes whether the steps stored for `chat` are surely its own. Once
    /// they aren't, those read are forgotten.
    fn owns_steps(&mut self, chat: &QuickChatKey, own: bool) {
        self.reading(chat);
        ShownBy::apply_key(&mut self.readings, chat, |held| {
            held.get_mut(chat).is_some_and(|reading| {
                let changed = std::mem::replace(&mut reading.stored.own, own) != own;
                changed | (!own && reading.stored.drop_steps())
            })
        });
    }

    /// The turns of `chat`, whose follow hands over what it receives.
    pub(super) fn turns(&mut self, chat: &QuickChatKey) -> &mut turns::Turns {
        &mut self.reading(chat).turns
    }
}

/// Reads what the panes in sight want, over each chat's own route, and
/// drops what none wants any more. Returns whether a window may draw
/// something else now.
pub(super) fn poll(s: &mut App) -> bool {
    let wanted = wanted(s);
    let kept: HashSet<QuickChatKey> = s
        .windows
        .ids()
        .into_iter()
        .flat_map(|window| area::visits(s, window))
        .map(|visit| visit.shown.chat.clone())
        .collect();
    let own = cache::their_own(s);
    let before = crate::shown::write_stamp();
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let host = &mut s.data.quick_sessions;
    host.readers.forget_left(&kept);
    let known: Vec<QuickChatKey> = ShownBy::peek(&host.readers.readings)
        .keys()
        .filter(|chat| !wanted.contains_key(*chat))
        .cloned()
        .collect();
    for chat in known {
        poll_chat(live, host, &chat, Wants::default(), own.contains(&chat));
    }
    for (chat, wants) in &wanted {
        poll_chat(live, host, chat, *wants, own.contains(chat));
    }
    crate::shown::write_stamp() != before
}

fn poll_chat(
    live: &Live,
    host: &mut super::Host,
    chat: &QuickChatKey,
    wants: Wants,
    owns_steps: bool,
) {
    let transcript = host.chats.transcripts.of(chat);
    host.readers
        .transcript_at(chat, transcript.map(Transcript::revision));
    host.readers.owns_steps(chat, owns_steps);
    let claim = host.chats.claim(chat);
    let route = host
        .chats
        .held_route(chat)
        .filter(|_| host.chats.sendable(chat) && host.chats.claims(chat, claim));
    let Some(route) = route else {
        // Nobody can answer now. What was read stays to be shown.
        let reading = host.readers.reading(chat);
        reading.breakdown.demand = None;
        reading.meta.demand = None;
        reading.states.demand = None;
        reading.stored.steps.demand = None;
        host.readers.with_steps(chat, Stored::drop_older);
        return;
    };
    let turn_ended = host
        .chats
        .transcripts
        .of(chat)
        .is_some_and(|transcript| host.readers.turns(chat).ended_since(claim, transcript));
    let to = To {
        live,
        chat,
        route: &route,
        claim,
    };
    to.section(
        host,
        wants.breakdown,
        turn_ended,
        "token_breakdown",
        context::breakdown,
        |reading| &mut reading.breakdown,
    );
    to.section(
        host,
        wants.meta,
        turn_ended,
        "meta",
        context::meta,
        |reading| &mut reading.meta,
    );
    to.states(host, wants.states, turn_ended);
    to.steps(host, wants.steps && owns_steps);
    to.older_steps(host, wants.steps && owns_steps, wants.older_steps);
}

/// Where a chat's requests go: the chat, its route and the claim it is read
/// under.
struct To<'a> {
    live: &'a Live,
    chat: &'a QuickChatKey,
    route: &'a QuickReached,
    claim: u64,
}

impl To<'_> {
    /// Keeps one section of what Magic Context has read while it is `wanted`.
    fn section<T: PartialEq + Renewed + Send + 'static>(
        &self,
        host: &mut super::Host,
        wanted: bool,
        turn_ended: bool,
        name: &'static str,
        decode: fn(&[u8]) -> Result<T, String>,
        of: fn(&mut Reading) -> &mut Section<T>,
    ) {
        let session = session_of(self.chat);
        let fetch = move |route: QuickReached| async move {
            context::fetch_section_exact(&route.conn, name, decode, &session)
                .await
                .map_err(|failure| failure.reason)
        };
        self.read(host, wanted, turn_ended, fetch, of);
    }

    /// Reads the stored model steps while they are `wanted`: once, however
    /// long that is.
    fn steps(&self, host: &mut super::Host, wanted: bool) {
        let Some(stored) = cache::stored_as(self.chat) else {
            return;
        };
        let fetch =
            move |route: QuickReached| async move { history::fetch(&route.conn, &stored).await };
        self.read(host, wanted, false, fetch, |reading| {
            &mut reading.stored.steps
        });
    }

    /// Reads a page of the steps before those held once `near` their oldest,
    /// one at a time. An answer counts only while the steps are `wanted`.
    fn older_steps(&self, host: &mut super::Host, wanted: bool, near: bool) {
        let Some(session) = cache::stored_as(self.chat) else {
            return;
        };
        let steps = &host.readers.reading(self.chat).stored.steps;
        let settled = steps
            .demand
            .as_ref()
            .is_some_and(|demand| demand.out.is_none());
        if !wanted || !settled {
            host.readers.with_steps(self.chat, Stored::drop_older);
            return;
        }
        host.readers.with_steps(self.chat, |stored| {
            stored.older_claim.replace(self.claim) != Some(self.claim)
                && stored
                    .loaded()
                    .is_some_and(|loaded| loaded.connection_changed(true))
        });
        if !near {
            return;
        }
        let request = host.readers.next_request();
        let mut before = None;
        host.readers.with_steps(self.chat, |stored| {
            before = stored.loaded().and_then(Loaded::begin_older);
            if before.is_some() {
                stored.older_out = Some(request);
            }
            before.is_some()
        });
        let Some(before) = before else {
            return;
        };
        let (claim, chat, route) = (self.claim, self.chat.clone(), self.route.clone());
        let out = self.live.out.clone();
        self.live.runtime.spawn(async move {
            let answer = history::fetch_older(&route.conn, &session, before).await;
            out.change(move |data| {
                let host = &mut data.quick_sessions;
                if !host.chats.claims(&chat, claim) {
                    return;
                }
                host.readers.with_steps(&chat, |stored| {
                    if stored.older_out != Some(request) {
                        return false;
                    }
                    stored.older_out = None;
                    if let Some(loaded) = stored.loaded() {
                        loaded.add_older(&session, answer);
                    }
                    true
                });
            });
        });
    }

    /// Keeps what `fetch` asks for read while it is `wanted`.
    fn read<T, F>(
        &self,
        host: &mut super::Host,
        wanted: bool,
        turn_ended: bool,
        fetch: impl FnOnce(QuickReached) -> F,
        of: fn(&mut Reading) -> &mut Section<T>,
    ) where
        T: PartialEq + Renewed + Send + 'static,
        F: Future<Output = Result<T, String>> + Send + 'static,
    {
        let request = host.readers.next_request();
        let section = of(host.readers.reading(self.chat));
        if !wanted {
            section.demand = None;
            return;
        }
        let demand = match &mut section.demand {
            Some(demand) if demand.claim == self.claim => {
                demand.due |= turn_ended;
                demand
            }
            started => started.insert(Demand {
                claim: self.claim,
                out: None,
                due: true,
            }),
        };
        if !demand.due || demand.out.is_some() {
            return;
        }
        demand.due = false;
        demand.out = Some(request);
        let (claim, chat) = (self.claim, self.chat.clone());
        let answer = fetch(self.route.clone());
        let out = self.live.out.clone();
        self.live.runtime.spawn(async move {
            let answer = answer.await;
            out.change(move |data| {
                let host = &mut data.quick_sessions;
                // The claim says the route it was read over is the chat's
                // still: another one is followed under another claim.
                if !host.chats.claims(&chat, claim) {
                    return;
                }
                ShownBy::apply_key(&mut host.readers.readings, &chat, |held| {
                    held.get_mut(&chat)
                        .is_some_and(|reading| of(reading).answered(request, answer))
                });
            });
        });
    }

    /// Keeps the messages' states read while they are `wanted`, in rounds.
    fn states(&self, host: &mut super::Host, wanted: bool, turn_ended: bool) {
        let session = session_of(self.chat);
        let request = host.readers.next_request();
        let states = &mut host.readers.reading(self.chat).states;
        if !wanted {
            states.demand = None;
            return;
        }
        let started = !matches!(&states.demand, Some(demand) if demand.claim == self.claim);
        if started {
            states.demand = Some(StatesDemand {
                claim: self.claim,
                out: None,
                timer: None,
                ended: false,
            });
            if !states.read.held(&session) {
                states.read.acquire(&session);
            }
            states.read.start_over(&session);
        } else if turn_ended {
            states.read.read_again(&session);
        }
        if started || turn_ended {
            host.readers.older_failed.remove(self.chat);
        }
        let states = &mut host.readers.reading(self.chat).states;
        let (Some(demand), Some(transcript)) =
            (&mut states.demand, host.chats.transcripts.of(self.chat))
        else {
            return;
        };
        demand.ended &= !turn_ended;
        if demand.ended || demand.out.is_some() || demand.timer.is_some() {
            return;
        }
        let now = Instant::now();
        if let Some(wait) = states.read.wait(&session, now) {
            states.read.begin_wait(&session);
            demand.timer = Some(request);
            let (out, chat) = (self.live.out.clone(), self.chat.clone());
            self.live.runtime.spawn(async move {
                tokio::time::sleep(wait).await;
                out.change(move |data| {
                    data.quick_sessions
                        .readers
                        .reading(&chat)
                        .states
                        .timed(request, &session)
                });
            });
            return;
        }
        let Some(asked) = states.read.request(&session, transcript, now) else {
            return;
        };
        states.read.begin(&asked, now);
        demand.out = Some(request);
        let (route, claim, chat) = (self.route.clone(), self.claim, self.chat.clone());
        let out = self.live.out.clone();
        self.live.runtime.spawn(async move {
            let answer = map_states::fetch_exact(&route.conn, &asked).await;
            out.change(move |data| {
                let host = &mut data.quick_sessions;
                if !host.chats.claims(&chat, claim) {
                    return;
                }
                ShownBy::apply_key(&mut host.readers.readings, &chat, |held| {
                    held.get_mut(&chat)
                        .is_some_and(|reading| reading.states.answered(request, &asked, answer))
                });
            });
        });
    }
}

/// An answer that takes the place of an earlier one to the same question.
trait Renewed {
    /// Keeps of the answer `held` what this one doesn't replace.
    fn keep(&mut self, _held: &Self) {}
}

impl Renewed for Breakdown {}
impl Renewed for Meta {}
impl Renewed for Loaded {
    fn keep(&mut self, held: &Self) {
        self.keep_from(held);
    }
}

impl<T: PartialEq + Renewed> Section<T> {
    /// Takes the answer to request `request`, unless another is waited for.
    /// Returns whether what the panes draw changed.
    fn answered(&mut self, request: u64, mut answer: Result<T, String>) -> bool {
        let waited = self
            .demand
            .as_mut()
            .is_some_and(|demand| demand.out.take_if(|out| *out == request).is_some());
        if !waited || answer.is_err() && matches!(self.answer, Some(Ok(_))) {
            return false;
        }
        if let (Ok(answer), Some(Ok(held))) = (&mut answer, &self.answer) {
            answer.keep(held);
        }
        let changed = self.answer.as_ref() != Some(&answer);
        self.answer = Some(answer);
        changed
    }
}

impl MessageStates {
    fn answered(
        &mut self,
        request: u64,
        asked: &MapRequest,
        answer: Result<States, String>,
    ) -> bool {
        let Some(demand) = self
            .demand
            .as_mut()
            .filter(|demand| demand.out == Some(request))
        else {
            return false;
        };
        demand.out = None;
        // An answer with none of the messages asked for would be the answer
        // to the same request again.
        demand.ended = !asked.advanced_by(&answer);
        self.read.apply(asked, answer);
        true
    }

    /// The timer of request `request` ran out.
    fn timed(&mut self, request: u64, session: &SessionRef) {
        if let Some(demand) = self.demand.as_mut()
            && demand.timer.take_if(|timer| *timer == request).is_some()
        {
            self.read.end_wait(session);
        }
    }
}

#[cfg(all(test, tests_in = "source"))]
mod tests;

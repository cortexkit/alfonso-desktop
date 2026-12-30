//! Astrocyte's live step feed: one row per model request made by a harness
//! session on this computer, such as OpenCode, Pi or Codex, with how much of
//! its prompt came from the provider's cache. Broca's runs, such as masons and
//! sidekicks, are not in it: Astrocyte's ledger prices those per run segment
//! instead of per step.
//!
//! The follower runs on the wire runtime. It subscribes first, reads the
//! history the feed holds, then reads again each time a notice says new steps
//! exist, so an idle window is never woken by a timer. Rows reach the window
//! through a channel and are kept last-row-wins per step, as the contract
//! requires. When the subscription ends for any reason, the follower
//! subscribes again and reads on from the last cursor it holds.
//!
//! The rows are decoded by Astrocyte's published crate, `cortexkit-usage-steps`,
//! whose test vectors pin the wire bytes. A day on a busy computer can hold
//! over a hundred thousand steps, so the store keeps only what readers use.

use std::{
    borrow::Borrow,
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    ops::Deref,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use cortexkit_usage_steps::{
    Cursor, MAX_READ_LIMIT, ReadReply, ReadRequest, StepRow, SubscribeRequest, Verdict,
};
use subc_client_rs::{CallError, SubscribeOptions};
use tokio::sync::mpsc;

use super::{Op, call_options, conn::Conn, decode};

mod compact;
use compact::{CacheCause, Shared};
pub use compact::{Count, ServiceTiers, Step};
pub mod current;
mod detailed;
pub use detailed::follow_cache;
pub mod history;
pub mod run_start;

#[cfg(test)]
mod memory_tests;

/// How long the feed holds a step, and so how long the app keeps one: a day,
/// counted back from the newest step held. Older steps are forgotten, so a
/// window left open for days holds one day of steps, as a fresh one does.
pub const KEPT_FOR_MS: u64 = 24 * 60 * 60 * 1000;

/// How far the newest step must move past the last forgetting before older
/// steps are looked for again, since looking goes through every step held.
const FORGET_EVERY_MS: u64 = 10 * 60 * 1000;

/// What the window knows of the feed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeedState {
    /// Not started, or reading the feed's history.
    Reading,
    /// Caught up, and following new steps as they arrive.
    Live,
    /// The follower stopped trying, and why, in words for the person.
    Refused(String),
    /// The follower will try again, and why it has to.
    Retrying(String),
}

/// The steps the feed has sent, one row per step, and the same steps shaped
/// for drawing.
///
/// A notice comes with nearly every new step. The steps are kept by session
/// so a read reshapes only the sessions whose steps changed; the rest of the
/// summary is shared with the one before.
/// A batch can use [`Steps::receive`] to update rows and state in arrival
/// order, then [`Steps::publish`] to make the latest finished read visible.
/// Until then, `summary` and `session` show the previous publication, not the
/// rows being received. A feed that starts over is read whole beside the
/// steps held, which stand until that read is finished.
pub struct Steps {
    store: Store,
    /// The steps of a feed that started over, until its first whole read is
    /// finished and they take the place of `store`.
    over: Option<Store>,
    /// Each session's shaped steps, by session id, as last built.
    built: HashMap<String, Arc<Session>>,
    /// The sessions whose rows changed since they were last shaped.
    changed: HashSet<Arc<str>>,
    /// The number of each held session's rows ([`Self::rows_number`]).
    numbers: HashMap<Arc<str>, u64>,
    /// All changed rows belong to finished reads, so they can be shaped.
    finalized: bool,
    /// The shaped sessions have not yet been published together.
    summary_dirty: bool,
    /// Compact charts are published separately from the rows used by the step log.
    compact: Option<current::Version>,
    offered: Option<Option<current::Version>>,
    scoped: HashMap<String, Scoped>,
    /// Full bars from before switching to compact charts, until an open Cache pane's scoped read answers.
    before_compact: HashMap<String, Arc<Session>>,
    #[cfg(test)]
    publications: usize,
    pub summary: Arc<Summary>,
    pub state: FeedState,
    /// How the feed has answered lately.
    pub misses: super::misses::Misses,
    /// Counts the reads that brought new steps, so a reader of another
    /// ledger view, such as the Runs list, can tell the feed moved.
    pub revision: u64,
}

#[derive(Default)]
struct Scoped {
    steps: Steps,
    /// Only the full pane looks up former harnesses. A one-harness Step Log
    /// read must not take the place of a chart that shows all of them.
    wants_cache: bool,
    cache_ready: bool,
}

impl Steps {
    /// Applies one follower event, returning a new summary if a finished
    /// read changed it.
    pub fn apply(&mut self, event: Event) -> Option<Arc<Summary>> {
        self.receive(event);
        self.publish()
    }

    /// Applies what the follower learned, returning whether rows or feed
    /// state changed. The new summary isn't visible until [`Self::publish`].
    pub fn receive(&mut self, event: Event) -> bool {
        match event {
            Event::Reply(reply) if self.over.is_some() => self.receive_over(reply),
            Event::Reply(reply) => {
                let more = reply.next.is_some();
                let has_rows = !reply.rows.is_empty();
                if more && has_rows {
                    // Keep the last finished read available for publication,
                    // even if this batch ends with an unfinished read.
                    self.shape_finalized();
                }
                for row in reply.rows {
                    self.store.apply(row, &mut self.changed);
                }
                if more {
                    return has_rows;
                }
                // Prune at the original boundary: a later row might reuse
                // a step identity that this read evicted.
                let before = self.len();
                self.store.forget_old(&mut self.changed);
                let changed = has_rows
                    || (!self.finalized && !self.changed.is_empty())
                    || self.len() != before;
                if changed {
                    self.finalized = true;
                    self.revision += 1;
                }
                changed
            }
            Event::Restart => {
                self.over = Some(Store::default());
                false
            }
            Event::Strategy(compact) => self.offered.replace(compact) != Some(compact),
            Event::Chart(version, sessions) => {
                if self.compact == Some(version)
                    && sessions.len() == self.built.len()
                    && sessions.iter().all(|session| {
                        self.built
                            .get(&session.session)
                            .is_some_and(|held| Arc::ptr_eq(held, session) || held == session)
                    })
                {
                    return false;
                }
                self.over = None;
                self.changed.clear();
                self.finalized = false;
                if self.compact.is_none()
                    || self.compact == Some(current::Version::V2) && version == current::Version::V1
                {
                    self.before_compact = std::mem::take(&mut self.built);
                }
                self.compact = Some(version);
                self.built = sessions
                    .into_iter()
                    .map(|session| (session.session.clone(), session))
                    .collect();
                self.summary_dirty = true;
                self.revision += 1;
                true
            }
            Event::State(state) => {
                let lasts = match &state {
                    FeedState::Live => {
                        self.misses.answered();
                        false
                    }
                    FeedState::Retrying(_) => self.misses.failed(),
                    FeedState::Reading | FeedState::Refused(_) => false,
                };
                if state == self.state {
                    return lasts;
                }
                crate::log_line!("cache feed: {state:?}, {} steps held", self.len());
                self.state = state;
                true
            }
        }
    }

    /// The state to show: a feed that answered and then failed once is still
    /// shown as live, since the next try often answers.
    pub fn shown_state(&self) -> &FeedState {
        if matches!(self.state, FeedState::Retrying(_)) && self.misses.waited_out() {
            &FeedState::Live
        } else {
            &self.state
        }
    }

    /// Takes a page of a feed that started over. Its last page puts every
    /// step read since in the place of those held.
    fn receive_over(&mut self, reply: ReadReply) -> bool {
        let Some(over) = &mut self.over else {
            return false;
        };
        let more = reply.next.is_some();
        let mut read = HashSet::new();
        for row in reply.rows {
            over.apply(row, &mut read);
        }
        if more {
            return false;
        }
        let mut store = self.over.take().unwrap_or_default();
        store.forget_old(&mut read);
        // The rows of another store are other rows, so every session of
        // either is shaped again, and one that is only in the old goes.
        self.changed.extend(self.store.sessions.keys().cloned());
        self.changed.extend(store.sessions.keys().cloned());
        if self.compact.take().is_some() {
            self.changed
                .extend(self.built.keys().map(|id| Arc::from(id.as_str())));
            self.before_compact.clear();
        }
        self.store = store;
        self.finalized = true;
        self.revision += 1;
        true
    }

    /// Publishes the latest finished read, leaving any later unfinished
    /// read out of the summary.
    pub fn publish(&mut self) -> Option<Arc<Summary>> {
        self.shape_finalized();
        if !std::mem::take(&mut self.summary_dirty) {
            return None;
        }
        let mut sessions: Vec<Arc<Session>> = self.built.values().cloned().collect();
        sessions.sort_by(|a, b| {
            b.last_at()
                .cmp(&a.last_at())
                .then_with(|| a.session.cmp(&b.session))
        });
        self.summary = Arc::new(Summary { sessions });
        #[cfg(test)]
        {
            self.publications += 1;
        }
        Some(self.summary.clone())
    }

    /// How many steps are held.
    pub fn len(&self) -> usize {
        if self.is_compact() {
            self.summary
                .sessions
                .iter()
                .map(|session| session.bars.len())
                .sum()
        } else {
            self.store.len
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_compact(&self) -> bool {
        self.compact.is_some()
    }

    /// The format of the chart on screen, even during a new catalog's first read.
    pub fn chart_version(&self) -> Option<current::Version> {
        self.compact
    }

    pub fn offered_compact(&self) -> Option<bool> {
        self.offered.map(|version| version.is_some())
    }

    pub fn offered_version(&self) -> Option<current::Version> {
        self.offered.flatten()
    }

    /// Full rows asked for by a detail view. A partial catch-up belongs to
    /// the request, not the view that has to keep displaying the last answer.
    pub fn scope(&self, session: &str) -> Option<&Steps> {
        self.scoped
            .get(session)
            .map(|scoped| &scoped.steps)
            .filter(|steps| matches!(steps.shown_state(), FeedState::Live) || steps.revision != 0)
    }

    pub fn cache_scope(&self, session: &str) -> Option<&Steps> {
        let scoped = self.scoped.get(session)?;
        (scoped.wants_cache && scoped.cache_ready).then_some(&scoped.steps)
    }

    pub fn wants_cache(&self, session: &str) -> bool {
        self.scoped
            .get(session)
            .is_some_and(|scoped| scoped.wants_cache)
    }

    pub fn want_scope(&mut self, session: String, cache: bool) -> bool {
        use std::collections::hash_map::Entry;
        match self.scoped.entry(session) {
            Entry::Vacant(at) => {
                at.insert(Scoped {
                    wants_cache: cache,
                    ..Scoped::default()
                });
                true
            }
            Entry::Occupied(mut held) => {
                let held = held.get_mut();
                let changed = held.wants_cache != cache;
                held.wants_cache = cache;
                changed
            }
        }
    }

    pub fn before_compact(&self, session: &str) -> Option<&Arc<Session>> {
        self.before_compact.get(session)
    }

    pub fn receive_scope(&mut self, session: String, event: Event) -> bool {
        let scope = self.scoped.entry(session.clone()).or_default();
        let before = matches!(scope.steps.shown_state(), FeedState::Live);
        let whole = matches!(&event, Event::Reply(reply) if reply.next.is_none())
            || matches!(&event, Event::State(FeedState::Refused(_)));
        let changed = scope.steps.apply(event).is_some();
        let newly_ready = whole && scope.cache_ready != scope.wants_cache;
        if newly_ready {
            scope.cache_ready = scope.wants_cache;
        }
        if changed || newly_ready || before != matches!(scope.steps.shown_state(), FeedState::Live)
        {
            if scope.cache_ready {
                self.before_compact.remove(&session);
            }
            self.revision += 1;
            return true;
        }
        false
    }

    pub fn retain_scopes(&mut self, retain: impl Fn(&str) -> bool) -> bool {
        let before = (self.scoped.len(), self.before_compact.len());
        self.scoped.retain(|session, _| retain(session));
        self.before_compact.retain(|session, _| retain(session));
        if self.is_compact() && self.before_compact.is_empty() && !self.store.sessions.is_empty() {
            self.store = Store::default();
            self.numbers.clear();
        }
        if (self.scoped.len(), self.before_compact.len()) != before {
            self.revision += 1;
            return true;
        }
        false
    }

    /// Every row held for `session`, in no particular order.
    pub fn session_rows<'a>(&'a self, session: &str) -> impl Iterator<Item = &'a Arc<Step>> {
        let detail = self.is_compact().then(|| self.scope(session)).flatten();
        detail.unwrap_or(self).store.session_rows(session)
    }

    /// The steps of session `id` shaped for drawing, as last built: one
    /// entry for each harness that labelled its steps, when it has any that
    /// reported usage.
    pub fn session(&self, id: &str) -> impl Iterator<Item = &Arc<Session>> {
        self.summary
            .sessions
            .iter()
            .filter(move |session| session.session == id)
    }

    /// A number for the rows held for `session`: another one after any of
    /// them changed, and 0 while there are none. No two feeds share one, so
    /// what was made from a session's rows stands as long as its number does.
    /// Rows that report no usage count too, which the shaped session leaves
    /// out: they still decide what [`Self::contains`].
    pub fn rows_number(&self, session: &str) -> u64 {
        self.numbers.get(session).copied().unwrap_or(0)
    }

    pub fn contains(&self, harness: &str, step_ref: &str) -> bool {
        self.store
            .identities
            .get(harness)
            .is_some_and(|rows| rows.contains(step_ref))
    }

    /// Shapes the changes from finished reads without sorting all sessions.
    fn shape_finalized(&mut self) {
        if !std::mem::take(&mut self.finalized) {
            return;
        }
        for session in std::mem::take(&mut self.changed) {
            if self.store.sessions.contains_key(&session) {
                self.numbers.insert(session.clone(), next_rows_number());
            } else {
                self.numbers.remove(&session);
            }
            match self.store.session(&session) {
                Some(shaped) => {
                    self.built.insert(session.to_string(), Arc::new(shaped));
                }
                None => {
                    self.built.remove(session.as_ref());
                }
            }
        }
        self.summary_dirty = true;
    }
}

impl Default for Steps {
    fn default() -> Self {
        Self {
            store: Store::default(),
            over: None,
            built: HashMap::new(),
            changed: HashSet::new(),
            numbers: HashMap::new(),
            finalized: false,
            summary_dirty: false,
            compact: None,
            offered: None,
            scoped: HashMap::new(),
            before_compact: HashMap::new(),
            #[cfg(test)]
            publications: 0,
            summary: Arc::default(),
            state: FeedState::Reading,
            misses: Default::default(),
            revision: 0,
        }
    }
}

/// A number no session's rows in any feed had before.
fn next_rows_number() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// The identity index is partitioned by harness. Inside one harness, hash
/// and compare only the producer's reference, borrowed from the step itself.
struct Indexed {
    slot: usize,
    step: Arc<Step>,
}

impl Borrow<str> for Indexed {
    fn borrow(&self) -> &str {
        self.step.step_ref()
    }
}

impl PartialEq for Indexed {
    fn eq(&self, other: &Self) -> bool {
        self.step.step_ref() == other.step.step_ref()
    }
}

impl Eq for Indexed {}

impl Hash for Indexed {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.step.step_ref().hash(state);
    }
}

/// The rows the feed sent, the last one per step kept, as the contract
/// requires, and grouped by session.
#[derive(Default)]
struct Store {
    identities: HashMap<Arc<str>, HashSet<Indexed>>,
    sessions: HashMap<Arc<str>, HashSet<usize>>,
    rows: Vec<Option<Arc<Step>>>,
    /// Reuse forgotten slots, without changing a step's order of arrival.
    free: Vec<usize>,
    len: usize,
    shared: Shared,
    next_order: u64,
    /// The newest step's time when older steps were last forgotten.
    forgot_at: u64,
    /// The newest step's time held.
    newest_ms: u64,
}

impl Store {
    /// Keeps `row` as the latest for its step, noting its session, and the
    /// session it left if a newer row moved it, in `changed`.
    fn apply(&mut self, row: StepRow, changed: &mut HashSet<Arc<str>>) {
        self.newest_ms = self.newest_ms.max(row.occurred_at_ms);
        let existing = self.identities.get(row.harness.as_str()).and_then(|steps| {
            steps
                .get(row.step_ref.as_str())
                .map(|entry| (entry.slot, entry.step.order))
        });
        let (slot, order) = match existing {
            Some((slot, order)) => (slot, order),
            None => {
                self.len += 1;
                self.next_order += 1;
                let slot = self.free.pop().unwrap_or_else(|| {
                    self.rows.push(None);
                    self.rows.len() - 1
                });
                (slot, self.next_order)
            }
        };
        let step = self.shared.step(row, order);
        changed.insert(step.session_arc().clone());
        if let Some(old) = self.rows[slot].replace(step.clone()) {
            if old.session() != step.session() {
                self.remove_from_session(old.session(), slot);
                changed.insert(old.session_arc().clone());
            }
            self.shared.release(&old);
        }
        self.sessions
            .entry(step.session_arc().clone())
            .or_default()
            .insert(slot);
        self.identities
            .entry(step.harness_arc().clone())
            .or_default()
            .replace(Indexed { slot, step });
    }

    fn remove_from_session(&mut self, session: &str, slot: usize) {
        if let Some(steps) = self.sessions.get_mut(session) {
            steps.remove(&slot);
            if steps.is_empty() {
                self.sessions.remove(session);
            }
        }
    }

    fn session_rows(&self, session: &str) -> impl Iterator<Item = &Arc<Step>> {
        self.sessions
            .get(session)
            .into_iter()
            .flatten()
            .filter_map(|&slot| self.rows[slot].as_ref())
    }

    /// Forgets the steps more than [`KEPT_FOR_MS`] older than the newest one
    /// held, once the newest has moved [`FORGET_EVERY_MS`] since this last
    /// looked, noting their sessions in `changed`.
    fn forget_old(&mut self, changed: &mut HashSet<Arc<str>>) {
        if self.newest_ms < self.forgot_at + FORGET_EVERY_MS {
            return;
        }
        self.forgot_at = self.newest_ms;
        let before = self.newest_ms.saturating_sub(KEPT_FOR_MS);
        for slot in 0..self.rows.len() {
            if self.rows[slot]
                .as_ref()
                .is_none_or(|row| row.at_ms >= before)
            {
                continue;
            }
            let row = self.rows[slot].take().expect("slot held an old step");
            self.remove_from_session(row.session(), slot);
            if let Some(steps) = self.identities.get_mut(row.harness()) {
                steps.remove(row.step_ref());
                if steps.is_empty() {
                    self.identities.remove(row.harness());
                }
            }
            changed.insert(row.session_arc().clone());
            self.shared.release(&row);
            self.free.push(slot);
            self.len -= 1;
        }
    }

    /// `session`'s steps shaped for drawing, or none when it has no step that
    /// reported usage.
    ///
    /// Steps are grouped by session id alone and kept once per step. The feed
    /// keeps one row per harness and step, but the same step can arrive under
    /// two harness names from two sources (a runner's step events and the
    /// harness's own files); counting both would draw every step twice. Of
    /// two copies, a
    /// recorded one (`source: "file"`) wins over a runner's announcement,
    /// which Astrocyte means it to replace; otherwise the one first seen
    /// later wins, as within one harness.
    fn session(&self, session: &str) -> Option<Session> {
        let mut kept: Vec<&Arc<Step>> = self
            .session_rows(session)
            .filter(|row| row.reported_usage())
            .collect();
        if kept.is_empty() {
            return None;
        }
        kept.sort_by_key(|kept| kept.order);
        let mut by_step: HashMap<&str, &Arc<Step>> = HashMap::new();
        let mut harness: Option<(u64, &str)> = None;
        let mut model: Option<(u64, &str, Option<&str>)> = None;
        for row in kept {
            let held = by_step.get(row.step_ref());
            if !held.is_some_and(|held| held.recorded && !row.recorded) {
                by_step.insert(row.step_ref(), row);
            }
            if harness.is_none_or(|(at, _)| at <= row.at_ms) {
                harness = Some((row.at_ms, row.harness()));
            }
            if let Some(name) = row.model()
                && model.is_none_or(|(at, _, _)| at <= row.at_ms)
            {
                model = Some((row.at_ms, name, row.provider()));
            }
        }
        let mut bars: Vec<Bar> = by_step
            .into_values()
            .map(|step| Bar { step: step.clone() })
            .collect();
        bars.sort_by_key(|bar| (bar.at_ms, bar.step.order));
        Some(Session {
            harness: harness.map_or_else(String::new, |(_, h)| h.to_string()),
            session: session.to_string(),
            model: model.map(|(_, name, _)| name.to_string()),
            provider: model.and_then(|(_, _, provider)| provider.map(str::to_string)),
            bars,
        })
    }
}
/// What the follower tells the window.
pub enum Event {
    Reply(ReadReply),
    Chart(current::Version, Vec<Arc<Session>>),
    /// What the catalog and any refusal say is usable, before its read lands.
    Strategy(Option<current::Version>),
    /// The cursor was older than the feed holds; the history is read again
    /// from the start, and takes the place of what the window kept once it is
    /// whole.
    Restart,
    State(FeedState),
}

/// Why a stretch of following stopped.
enum Stop {
    RouteDead,
    /// Retrying cannot help: the person has to change something first.
    Refused(String),
    /// Trying again later may work.
    Retry(String),
    /// The window is gone.
    Closed,
}

/// Follows the feed over `conn`, sending what it learns to `tx` until its
/// receiver is gone. Each computer's Astrocyte holds only the steps made on
/// that computer: this computer's feed, or a paired computer's over its link
/// for the Alfonsos it holds.
pub async fn follower(conn: Conn, tx: mpsc::UnboundedSender<Event>) {
    follow(conn, None, tx).await;
}

/// A detail view needs the full rows of its own chat, not all the computer's rows.
pub async fn follow_session(
    conn: Conn,
    session: history::Session,
    tx: mpsc::UnboundedSender<Event>,
) {
    if send(&tx, Event::Restart).is_ok() {
        follow(conn, Some(session), tx).await;
    }
}

async fn follow(conn: Conn, session: Option<history::Session>, tx: mpsc::UnboundedSender<Event>) {
    let mut after: Option<Cursor> = None;
    let mut delay = Duration::from_secs(1);
    while !tx.is_closed() {
        let stop = match follow_once(&conn, session.as_ref(), &mut after, &tx).await {
            // Astrocyte ended the stream cleanly, as when it restarts:
            // subscribe again shortly.
            Ok(()) => {
                delay = Duration::from_secs(1);
                tokio::time::sleep(super::REOPEN_AFTER).await;
                continue;
            }
            Err(stop) => stop,
        };
        let state = match stop {
            Stop::Closed => return,
            Stop::Refused(reason) => {
                let _ = tx.send(Event::State(FeedState::Refused(reason)));
                return;
            }
            Stop::RouteDead => None,
            Stop::Retry(reason) => Some(FeedState::Retrying(reason)),
        };
        if let Some(state) = state
            && tx.send(Event::State(state)).is_err()
        {
            return;
        }
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(30));
    }
}

/// One subscription's life: subscribe, catch up, then read on each notice
/// until the subscription ends.
async fn follow_once(
    conn: &Conn,
    session: Option<&history::Session>,
    after: &mut Option<Cursor>,
    tx: &mpsc::UnboundedSender<Event>,
) -> Result<(), Stop> {
    // Subscribe before reading, so no step committed during the read is missed.
    let options = SubscribeOptions {
        event_buffer: 64,
        ..Default::default()
    };
    let mut request = SubscribeRequest::new();
    if let Some(session) = session {
        request = request.for_session(&session.harness, &session.session);
    }
    let mut subscription = conn
        .watch(Op::UsageStepsSubscribe, &request, options)
        .await
        .map_err(watch_stop)?;
    read_to_through(conn, session, after, tx).await?;
    send(tx, Event::State(FeedState::Live))?;
    // A step that has just finished can take a few seconds to commit.
    tokio::time::sleep(Duration::from_secs(3)).await;
    read_to_through(conn, session, after, tx).await?;
    while subscription.next().await.is_some() {
        // A notice only says new steps may exist; the read brings them.
        read_to_through(conn, session, after, tx).await?;
    }
    // A refusal, a closed route or falling behind ends the stream as an
    // error.
    subscription.ended().await.map_err(watch_stop)
}

fn watch_stop(error: CallError) -> Stop {
    if super::watch_route_dead("astrocyte", &error) {
        Stop::RouteDead
    } else {
        stop_for(error)
    }
}

/// Reads pages until the feed has nothing newer than `after`.
async fn read_to_through(
    conn: &Conn,
    session: Option<&history::Session>,
    after: &mut Option<Cursor>,
    tx: &mpsc::UnboundedSender<Event>,
) -> Result<(), Stop> {
    loop {
        let mut read = ReadRequest::new();
        if let Some(session) = session {
            read = read.for_session(&session.harness, &session.session);
        }
        read.after = after.clone();
        read.limit = Some(MAX_READ_LIMIT);
        let reply = match conn.call(Op::UsageStepsRead, &read, call_options()).await {
            Ok(bytes) => decode::<ReadReply>(&bytes).map_err(|error| {
                Stop::Retry(format!(
                    "{} sent a step page this app cannot read: {error}.",
                    crate::module_names::ASTROCYTE,
                ))
            })?,
            Err(CallError::Module(refusal)) if place_refused(after.is_some(), &refusal.code) => {
                // The feed doesn't hold that place: start over from the
                // oldest row.
                *after = None;
                send(tx, Event::Restart)?;
                continue;
            }
            Err(error) => return Err(stop_for(error)),
        };
        *after = Some(reply.resume_after().clone());
        let more = reply.next.is_some();
        send(tx, Event::Reply(reply))?;
        if !more {
            return Ok(());
        }
    }
}

/// Whether a read that named a place in the feed was refused for that place.
/// A place can be too old, or come from ahead of the feed when its module
/// went back to an earlier state (a restored backup, an update taken back).
/// Its first version calls the second `invalid_request`, and would refuse the
/// same place again for good. Any other refusal says nothing about the place,
/// so the rows held stay.
fn place_refused(named: bool, code: &str) -> bool {
    named && matches!(code, "cursor_expired" | "invalid_request")
}

fn refusal(value: &serde_json::Value) -> Option<(&str, &str)> {
    let error = value.get("error").unwrap_or(value);
    Some((
        error.get("code")?.as_str()?,
        error.get("message")?.as_str()?,
    ))
}

fn send(tx: &mpsc::UnboundedSender<Event>, event: Event) -> Result<(), Stop> {
    tx.send(event).map_err(|_| Stop::Closed)
}

fn stop_for(error: CallError) -> Stop {
    match error {
        other if super::conn::ReadNotShared::from_call(&other).is_some() => {
            Stop::Refused(super::out_of_reach("The cache feed", &other))
        }
        CallError::Module(refusal) if refusal.code == "not_permitted" => Stop::Refused(
            concat!(
                crate::module_name!(ASTROCYTE),
                " does not let this app read the cache feed."
            )
            .into(),
        ),
        CallError::Module(refusal) => Stop::Retry(super::read_refusal(
            "astrocyte",
            "the steps",
            &refusal.code,
            &refusal.message,
            true,
            None,
        )),
        other => Stop::Retry(super::out_of_reach("The cache feed", &other)),
    }
}

/* ------------------------------------------------- the feed for drawing */

/// How a step's prompt fared, which every square, bar and count follows, so
/// the colours drawn always agree with the busts counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fared {
    /// At least nine tenths of the prompt came from cache.
    Hit,
    /// Less than that, without losing most of the cached prefix.
    Part,
    /// It lost most or all of its cached prefix, however much it kept.
    Bust,
    /// It cannot be judged, such as a session's first step.
    Unjudged,
}

impl Fared {
    pub fn of(bust: bool, share: Option<f64>) -> Self {
        match (bust, share) {
            (true, _) => Self::Bust,
            (false, None) => Self::Unjudged,
            (false, Some(share)) if share >= 0.9 => Self::Hit,
            (false, Some(_)) => Self::Part,
        }
    }
}

/// A step's cache verdict, small enough to copy into every bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    ColdStart,
    Stable,
    Warning,
    Bust,
    FullBust,
    Unknown,
    /// A verdict newer than this app; shown as its own, never as unknown.
    Other,
}

impl Health {
    pub fn of(verdict: &Verdict) -> Self {
        match verdict {
            Verdict::ColdStart => Health::ColdStart,
            Verdict::Stable => Health::Stable,
            Verdict::Warning => Health::Warning,
            Verdict::Bust => Health::Bust,
            Verdict::FullBust => Health::FullBust,
            Verdict::Unknown => Health::Unknown,
            _ => Health::Other,
        }
    }

    /// The verdict in words for the person.
    pub fn label(self) -> &'static str {
        match self {
            Health::ColdStart => "First step of the session",
            Health::Stable => "Prefix intact",
            Health::Warning => "Part of the prefix lost",
            Health::Bust => "Most of the prefix lost",
            Health::FullBust => "Nothing read from cache",
            Health::Unknown => "Cannot be judged",
            Health::Other => "A verdict this app does not know",
        }
    }
}

/// Why a step's prompt was rewritten, in words for the person, to follow its
/// verdict: Astrocyte works the cause out once per step, from what the
/// runner reported of this step and the one before. None for a step it gave
/// no cause, as one that kept its prefix.
pub fn cause_words(row: &StepRow) -> Option<&'static str> {
    row.cause
        .as_ref()
        .map(|cause| CacheCause::of(cause).words())
}

/// Whether a step reported any prompt tokens: uncached input, a cache read or
/// a cache write. One that reported none can't be judged for its cache. Pi
/// stores a request whose reply stream ended with nothing in it (HTTP 200, no
/// content, no usage) as such a step, and drawn as a step it reads as a bust
/// and a reduced context although the next request reads the whole prefix.
/// Such steps are left out of every chart, count and rate.
pub fn reported_usage(row: &StepRow) -> bool {
    has_prompt(row.prompt)
}

fn has_prompt(prompt: u64) -> bool {
    prompt > 0
}

/// A figure built on a count the producer estimated, where room is short,
/// as on a step's closed row or in a table cell: "≈12".
pub fn approx_short(estimated: bool, figure: String) -> String {
    if estimated {
        format!("≈{figure}")
    } else {
        figure
    }
}

/// The same in words, for a step's details, a hover tip and what a screen
/// reader says: "about 12".
pub fn approx_words(estimated: bool, figure: String) -> String {
    if estimated {
        format!("about {figure}")
    } else {
        figure
    }
}

/// What a screen reader says for words that hold a figure [`approx_short`]
/// marked, as in a cell or a pane's header: each "≈" is said "about ".
/// None for words with no mark, which are said as shown.
pub fn approx_spoken(words: &str) -> Option<String> {
    words.contains('≈').then(|| words.replace('≈', "about "))
}

/// One step as the window draws it. Cloning shares the step without needing
/// the store, so a summary can outlive the read that built it.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub step: Arc<Step>,
}

impl Deref for Bar {
    type Target = Step;

    fn deref(&self) -> &Step {
        &self.step
    }
}

impl Bar {
    /// Only for grouping a cache chart. An opaque turn key is not a harness run ID.
    pub fn cache_turn_key(&self) -> Option<&str> {
        self.turn().or_else(|| self.run_id())
    }

    /// Tokens read from cache, or none when the step's cache health cannot be
    /// judged: a session's first step, an unknown verdict, or an empty prompt.
    pub fn cached(&self) -> Option<u64> {
        (!matches!(self.health, Health::ColdStart | Health::Unknown) && self.reported_usage())
            .then(|| self.cache_read().unwrap_or(0))
    }

    /// The step lost most or all of its cached prefix.
    pub fn bust(&self) -> bool {
        matches!(self.health, Health::Bust | Health::FullBust)
    }

    /// The version of Magic Context's view the step was sent with, when the
    /// step is a bust whose cause is that view changing, so Magic Context can
    /// be asked why it built it.
    pub fn changed_view(&self) -> Option<u64> {
        (self.bust() && self.step.cause == Some(CacheCause::ViewChanged))
            .then(|| self.step.view_version())
            .flatten()
    }

    /// What happened to the step's cached prefix, and why when Astrocyte
    /// says: "Nothing read from cache: the cache expired between steps".
    pub fn prefix_words(&self) -> String {
        match self.step.cause.map(CacheCause::words) {
            Some(cause) => format!("{}: {cause}", self.health.label()),
            None => self.health.label().to_string(),
        }
    }

    /// The share of the prompt read from cache, when it can be judged.
    pub fn share(&self) -> Option<f64> {
        self.cached()
            .map(|cached| cached as f64 / self.prompt as f64)
    }

    /// The prompt includes a count the producer estimated.
    pub fn prompt_estimated(&self) -> bool {
        self.estimated(Count::Prompt)
    }

    /// [`Self::cached`] is the producer's estimate: the step can be judged,
    /// and its cache read was estimated.
    pub fn cached_estimated(&self) -> bool {
        self.cached().is_some() && self.estimated(Count::CacheRead)
    }
}

/// One session's steps, oldest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub harness: String,
    pub session: String,
    /// The model of the newest step that names one.
    pub model: Option<String>,
    /// The provider that step names, when it names one.
    pub provider: Option<String>,
    pub bars: Vec<Bar>,
}

impl Session {
    pub fn last_at(&self) -> u64 {
        self.bars.last().map_or(0, |bar| bar.at_ms)
    }
}

/// The feed shaped for drawing, rebuilt when a read catches up rather than on
/// every frame.
#[derive(Default)]
pub struct Summary {
    /// Sessions, the most recently active first.
    pub sessions: Vec<Arc<Session>>,
}

/// Spending Tracker's pinned read of stopped steps' usage: a step its
/// provider reported, one with estimated output, and a crash with estimated
/// input and no output count.
#[cfg(any(test, feature = "test-support"))]
pub fn estimated_sample() -> ReadReply {
    decode(fixture!("usage-steps-estimated-v1/reply-feed-read.json").as_bytes()).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cortexkit_usage_steps::Cause;

    #[test]
    fn a_refused_place_starts_the_feed_over_and_any_other_refusal_keeps_the_rows() {
        assert!(place_refused(true, "cursor_expired"));
        assert!(place_refused(true, "invalid_request"));
        // Without a place there is none to give up, and starting over again
        // and again would never end.
        assert!(!place_refused(false, "cursor_expired"));
        assert!(!place_refused(false, "invalid_request"));
        assert!(!place_refused(true, "store_unavailable"));
        assert!(!place_refused(true, "not_permitted"));
    }

    #[test]
    fn step_speed_feed_replays_announcements_replacements_and_file_rows() {
        let announced = fixture_bytes!("usage-steps-service-tier-v1/01-announced-feed.json");
        let recorded = fixture_bytes!("usage-steps-service-tier-v1/02-recorded-feed.json");
        let files = fixture_bytes!("usage-steps-service-tier-v1/03-file-feed.json");
        let mut steps = Steps::default();
        steps.apply(Event::Reply(decode(announced).unwrap()));
        let session = "ses_synthetic_levels";
        let before: HashMap<_, _> = steps
            .session_rows(session)
            .map(|step| (step.step_ref().to_string(), step.clone()))
            .collect();
        assert_eq!(before.len(), 6);
        assert!(
            before
                .values()
                .all(|step| *step.service_tiers() == ServiceTiers::default())
        );

        steps.apply(Event::Reply(decode(recorded).unwrap()));
        assert_eq!(steps.len(), 6, "updates replace their announced rows");
        let runner = [
            ("att_retry_2", None, None),
            ("att_fallback", Some("priority"), Some("standard")),
            ("att_handed_on", Some("fast"), Some("standard")),
            ("att_other_served", Some("fast"), Some("provider-special")),
            ("att_flex", Some("flex"), None),
            ("att_unrecorded", None, None),
        ];
        let tiers = |applied: Option<&str>, served: Option<&str>| ServiceTiers {
            applied: applied.map(Into::into),
            served: served.map(Into::into),
        };
        for (reference, applied, served) in runner {
            let step = steps
                .session_rows(session)
                .find(|row| row.step_ref() == reference)
                .unwrap();
            assert_eq!(step.service_tiers(), &tiers(applied, served), "{reference}");
            assert_eq!(
                (step.id(), step.order),
                (before[reference].id(), before[reference].order)
            );
        }

        steps.apply(Event::Reply(decode(files).unwrap()));
        let session = "ses_synthetic_pi_levels";
        let pi: HashMap<_, _> = steps
            .session_rows(session)
            .map(|step| (step.step_ref(), step.service_tiers()))
            .collect();
        assert_eq!(
            pi,
            HashMap::from([
                ("pi:response:flex", &tiers(Some("flex"), None)),
                ("pi:response:standard", &tiers(None, None)),
                ("pi:response:unlisted", &tiers(None, None)),
                ("pi:response:old", &tiers(None, None)),
            ])
        );

        let mut future: serde_json::Value = serde_json::from_slice(recorded).unwrap();
        let rows = future["result"]["rows"].as_array_mut().unwrap();
        rows[2]["service_tier_applied"] = "future-tier".into();
        steps.apply(Event::Reply(
            decode(&serde_json::to_vec(&future).unwrap()).unwrap(),
        ));
        let step = steps
            .session_rows("ses_synthetic_levels")
            .find(|row| row.step_ref() == "att_other_served")
            .unwrap();
        assert_eq!(
            step.service_tiers(),
            &tiers(Some("future-tier"), Some("provider-special"))
        );
    }

    #[test]
    fn estimate_marks_stand_only_on_counts_a_step_has() {
        const ALL: [Count; 8] = [
            Count::Prompt,
            Count::CacheRead,
            Count::CacheWrite,
            Count::CacheWrite5m,
            Count::CacheWrite1h,
            Count::Input,
            Count::Output,
            Count::Reasoning,
        ];
        let marked = |row: &StepRow| {
            let step = Step::test_row(row.clone());
            ALL.into_iter()
                .filter(|count| step.estimated(*count))
                .collect::<Vec<_>>()
        };
        let [reported, output, input] = <[StepRow; 3]>::try_from(estimated_sample().rows).unwrap();
        assert_eq!(marked(&reported), []);
        assert_eq!(marked(&output), [Count::Output]);
        // The crash's estimated input is its whole prompt. It has no output
        // to mark.
        assert_eq!(marked(&input), [Count::Prompt, Count::Input]);

        // A name this app doesn't know marks nothing, and nor does a mark on
        // a count the row leaves out: that count is unknown, not zero.
        let mut odd = output.clone();
        odd.estimated = ["future_counter", "reasoning", "cache_read", "prompt"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(marked(&odd), []);

        // The split cache writes are parts of the cache write, so on their
        // own they leave the prompt unmarked.
        let mut split = reported.clone();
        split.cache_write = Some(40);
        split.cache_write_5m = Some(40);
        split.prompt += 40;
        split.estimated = vec!["cache_write_5m".into()];
        assert_eq!(marked(&split), [Count::CacheWrite5m]);
        split.estimated.push("cache_write".into());
        assert_eq!(
            marked(&split),
            [Count::Prompt, Count::CacheWrite, Count::CacheWrite5m]
        );
        let mut read = reported.clone();
        read.cache_read = Some(0);
        read.estimated = vec!["cache_read".into()];
        assert_eq!(marked(&read), [Count::Prompt, Count::CacheRead]);

        let mut every = reported;
        every.cache_read = Some(1);
        every.cache_write = Some(2);
        every.cache_write_5m = Some(1);
        every.cache_write_1h = Some(1);
        every.estimated = [
            "input",
            "cache_read",
            "cache_write",
            "cache_write_5m",
            "cache_write_1h",
            "output",
            "reasoning",
        ]
        .map(str::to_owned)
        .to_vec();
        assert_eq!(marked(&every), ALL);
        // A count too large to hold inline keeps its mark.
        let mut wide = output;
        wide.output = Some(u64::from(u32::MAX) + 7);
        assert_eq!(marked(&wide), [Count::Output]);
        assert_eq!(Step::test_row(wide).output(), Some(u64::from(u32::MAX) + 7));
    }

    /// The crate's pinned page: eight rows over five sessions, one of them
    /// sent twice.
    fn page() -> ReadReply {
        serde_json::from_str(fixture!("usage-steps-v1/reply-page.json")).unwrap()
    }

    /// The steps held after `replies`, each read as caught up.
    fn held(replies: impl IntoIterator<Item = ReadReply>) -> Steps {
        let mut steps = Steps::default();
        for mut reply in replies {
            reply.next = None;
            steps.apply(Event::Reply(reply));
        }
        steps
    }

    fn summary_of(replies: impl IntoIterator<Item = ReadReply>) -> Arc<Summary> {
        held(replies).summary.clone()
    }

    #[test]
    fn empty_final_keeps_the_published_summary_and_revision() {
        let mut steps = held([page()]);
        let before = steps.summary.clone();
        let mut empty = page();
        empty.rows.clear();
        empty.next = None;
        assert!(
            steps.apply(Event::Reply(empty)).is_none(),
            "an unchanged final reply must not publish"
        );
        assert!(Arc::ptr_eq(&before, &steps.summary));
        assert_eq!(steps.revision, 1);
    }

    #[test]
    fn a_burst_publishes_once_at_the_drain_boundary() {
        let mut steps = Steps::default();
        for i in 0..1_000 {
            let mut reply = page();
            reply.rows.truncate(1);
            reply.rows[0].step_ref = format!("step_{i}");
            reply.rows[0].occurred_at_ms += i;
            reply.next = None;
            steps.receive(Event::Reply(reply));
        }
        steps.publish();
        assert_eq!(steps.publications, 1, "publish once per drained batch");
        assert_eq!(
            steps.revision, 1_000,
            "each completed read advanced the feed"
        );
        assert_eq!(steps.summary.sessions[0].bars.len(), 1_000);
        let bars = &steps.summary.sessions[0].bars;
        assert_eq!(
            (bars[0].step_ref(), bars[999].step_ref()),
            ("step_0", "step_999"),
            "the session's steps are in time order"
        );
    }

    #[test]
    fn drained_pages_keep_completion_replacement_eviction_and_restart_boundaries() {
        let mut steps = Steps::default();
        let mut initial = page();
        let mut later = initial.rows[2].clone();
        later.occurred_at_ms = initial.rows[0].occurred_at_ms + KEPT_FOR_MS + 1;
        initial.rows.truncate(2);
        initial.next = None;
        let mut empty = initial.clone();
        empty.rows.clear();
        let mut amended = initial.clone();
        amended.rows.truncate(1);
        amended.rows[0].session = "ses_ex_c".into();
        amended.next = Some(amended.through.clone());
        let mut trailing = amended.clone();
        trailing.rows = vec![later];

        // Each published session, most recently active first, with its steps.
        let published = |steps: &Steps| {
            steps
                .summary
                .sessions
                .iter()
                .map(|s| {
                    let steps: Vec<_> = s.bars.iter().map(|b| b.step_ref().to_owned()).collect();
                    (s.session.clone(), steps)
                })
                .collect::<Vec<_>>()
        };
        // Sessions each holding the one step named beside it.
        let holding = |held: [(&str, &str); 2]| {
            held.map(|(session, step)| (session.to_owned(), vec![step.to_owned()]))
                .to_vec()
        };
        steps.apply(Event::Reply(initial.clone()));
        assert_eq!(
            published(&steps),
            holding([
                ("ses_ex_b", "run_ex_7#step_ex_1#1"),
                ("ses_ex_a", "msg_ex_0001")
            ])
        );

        steps.receive(Event::Reply(amended));
        assert!(
            steps.publish().is_none(),
            "a non-final page must not publish"
        );
        steps.receive(Event::Reply(empty.clone()));
        steps.receive(Event::State(FeedState::Live));
        steps.receive(Event::Reply(trailing));
        steps
            .publish()
            .expect("the empty final finished the amended page");
        assert_eq!(steps.state, FeedState::Live);
        assert_eq!(steps.revision, 2);
        assert_eq!(steps.len(), 3, "the trailing page has not been pruned yet");
        assert_eq!(
            published(&steps),
            holding([
                ("ses_ex_b", "run_ex_7#step_ex_1#1"),
                ("ses_ex_c", "msg_ex_0001")
            ])
        );

        steps
            .apply(Event::Reply(empty.clone()))
            .expect("the trailing page is finished");
        assert_eq!(steps.revision, 3);
        assert_eq!(steps.len(), 2);
        assert_eq!(
            published(&steps),
            holding([
                ("ses_ex_a", "msg_ex_0002"),
                ("ses_ex_b", "run_ex_7#step_ex_1#1")
            ])
        );

        steps.receive(Event::Reply(initial.clone()));
        steps.receive(Event::Restart);
        steps.receive(Event::Reply(empty));
        steps.publish().expect("the feed was read whole");
        assert!(steps.is_empty() && steps.summary.sessions.is_empty());
        assert_eq!(
            steps.revision, 5,
            "restart does not rewind the feed revision"
        );
        steps.apply(Event::Reply(initial));
        assert_eq!(steps.len(), 2, "the replay starts a fresh retention window");
    }

    /// A feed whose cursor expired is read from its start, a page at a time.
    /// The charts keep what they show until all of it is read.
    #[test]
    fn a_feed_that_starts_over_keeps_its_steps_until_it_is_read_whole() {
        let words = |steps: &Steps| {
            let sessions = steps.summary.sessions.iter();
            sessions
                .map(|s| {
                    let refs = s.bars.iter().map(|bar| bar.step_ref().to_owned());
                    (s.session.clone(), refs.collect::<Vec<_>>())
                })
                .collect::<Vec<_>>()
        };
        let mut whole = page();
        whole.next = None;
        let mut steps = Steps::default();
        steps.apply(Event::Reply(whole.clone()));
        let shown = words(&steps);
        assert!(shown.len() > 1);

        assert!(!steps.receive(Event::Restart), "nothing shown changed");
        let mut first = whole.clone();
        let rest = first.rows.split_off(1);
        first.next = Some(first.through.clone());
        assert!(steps.apply(Event::Reply(first)).is_none());
        assert_eq!(words(&steps), shown);
        let row = &whole.rows[2];
        assert!(steps.contains(&row.harness, &row.step_ref));
        let mut last = whole.clone();
        last.rows = rest;
        steps.apply(Event::Reply(last)).expect("the feed is whole");
        assert_eq!(words(&steps), shown);

        // A session the feed no longer holds goes with that read.
        steps.receive(Event::Restart);
        whole.rows.truncate(1);
        steps.apply(Event::Reply(whole));
        assert_eq!(steps.summary.sessions.len(), 1);
        assert_eq!(steps.len(), 1);
    }

    #[test]
    fn cache_feed_carries_run_identity_to_session_bars() {
        let mut row: serde_json::Value =
            serde_json::from_str(fixture!("usage-steps-v1/row-message-id.json")).unwrap();
        row["run_id"] = serde_json::json!("run_cache_example");
        let live = serde_json::json!({"result": {"rows": [row], "through": "c0000111"}});
        let reply: ReadReply = decode(&serde_json::to_vec(&live).unwrap()).unwrap();
        let summary = summary_of([reply]);
        assert_eq!(
            summary.sessions[0].bars[0].run_id(),
            Some("run_cache_example")
        );
    }

    #[test]
    fn a_page_is_read_from_inside_the_success_envelope() {
        let bare = fixture!("usage-steps-v1/reply-page.json");
        let wrapped = format!("{{\"result\":{bare}}}");
        let reply: ReadReply = decode(wrapped.as_bytes()).expect("a wrapped page decodes");
        assert_eq!(reply.rows.len(), 8);
        assert!(
            decode::<ReadReply>(bare.as_bytes()).is_err(),
            "a bare page is not what the surface sends"
        );
    }

    #[test]
    fn a_pinned_row_keeps_its_message_id() {
        let bare = fixture!("usage-steps-v1/row-message-id.json");
        let row: StepRow = serde_json::from_str(bare).expect("the pinned Pi row decodes");
        assert_eq!(row.harness, "pi");
        assert_eq!(row.session, "ses_ex_pi");
        assert_eq!(row.message_id.as_deref(), Some("entry_ex_1"));
        assert_ne!(Some(row.step_ref.as_str()), row.message_id.as_deref());

        let live = format!(r#"{{"result":{{"rows":[{bare}],"through":"c0000111"}}}}"#);
        let reply: ReadReply = decode(live.as_bytes()).expect("the live page decodes");
        assert_eq!(reply.rows, [row]);
    }

    #[test]
    fn each_cause_astrocyte_gives_is_worded_and_a_step_without_one_has_none() {
        let reply: ReadReply =
            decode(fixture!("usage-cache-causes-v1.1/reply-feed-read.json").as_bytes()).unwrap();
        let words = |step: &str| {
            let row = reply.rows.iter().find(|row| row.step_ref == step).unwrap();
            cause_words(row)
        };
        assert_eq!(
            words("cause-account_or_model_changed"),
            Some("the model or its account changed")
        );
        assert_eq!(
            words("cause-cache_expired"),
            Some("the cache expired between steps")
        );
        assert_eq!(
            words("cause-tools_or_system_changed"),
            Some("its tools or system prompt changed")
        );
        assert_eq!(
            words("cause-view_changed"),
            Some("Magic Context changed what the model sees")
        );
        assert_eq!(
            words("cause-signed_floor_moved"),
            Some("its signed reasoning changed")
        );
        assert_eq!(words("cause-unexplained"), Some("no cause was recorded"));
        // A bar says what happened to its prefix and why.
        let summary = summary_of([reply.clone()]);
        let bar = summary.sessions[0]
            .bars
            .iter()
            .find(|bar| bar.step.step_ref() == "cause-cache_expired")
            .unwrap();
        assert_eq!(
            bar.prefix_words(),
            "Nothing read from cache: the cache expired between steps"
        );
        // Only a bust Magic Context's changed view caused names that view,
        // so Magic Context can be asked why it built it.
        let view = |step: &str| {
            summary.sessions[0]
                .bars
                .iter()
                .find(|bar| bar.step.step_ref() == step)
                .unwrap()
                .changed_view()
        };
        assert_eq!(view("cause-view_changed"), Some(2));
        assert_eq!(view("cause-cache_expired"), None);
        assert_eq!(words("cause-none"), None);
        assert_eq!(words("baseline-1"), None);
        // A cause newer than this app reads as one, never as none.
        let mut row = reply.rows[1].clone();
        row.cause = Some(Cause::from_wire("a_later_cause"));
        assert_eq!(cause_words(&row), Some("a cause this app does not know"));
    }

    #[test]
    fn a_step_sent_twice_is_kept_once() {
        assert_eq!(held([page()]).len(), 7);
    }

    #[test]
    fn a_step_moved_to_another_session_keeps_its_order_and_releases_its_old_text() {
        let mut reply = page();
        reply.rows.truncate(1);
        let old_session = reply.rows[0].session.clone();
        let mut steps = held([reply.clone()]);
        let previous = steps.summary.clone();
        let revision = steps.revision;

        reply.rows[0].session = "new_session".into();
        reply.rows[0].model = Some("new_model".into());
        reply.next = None;
        let after = steps.apply(Event::Reply(reply)).unwrap();

        assert_eq!(steps.len(), 1);
        assert_eq!(steps.revision, revision + 1);
        assert_eq!(steps.session_rows(&old_session).count(), 0);
        assert!(!steps.store.shared.holds(&old_session));
        assert_eq!(after.sessions.len(), 1);
        assert_eq!(after.sessions[0].session, "new_session");
        assert_eq!(after.sessions[0].model.as_deref(), Some("new_model"));
        assert_eq!(
            after.sessions[0].bars[0].step.order,
            previous.sessions[0].bars[0].step.order
        );
        assert_eq!(previous.sessions[0].bars[0].session(), old_session);
    }

    #[test]
    fn compact_steps_keep_empty_ids_and_the_full_count_range() {
        let mut row = page().rows.remove(0);
        row.step_ref = "ref\0réf".into();
        row.message_id = Some(String::new());
        row.cache_read = Some(0);
        row.cache_write = Some(1);
        row.cache_write_5m = Some(2);
        row.cache_write_1h = Some(3);
        row.input = Some(4);
        row.output = None;
        row.reasoning = Some(6);
        row.view_version = Some(7);
        let counts = |step: &Step| {
            [
                step.cache_read(),
                step.cache_write(),
                step.cache_write_5m(),
                step.cache_write_1h(),
                step.input(),
                step.output(),
                step.reasoning(),
                step.view_version(),
            ]
        };
        let step = Step::test_row(row.clone());
        assert_eq!(step.step_ref(), "ref\0réf");
        assert_eq!(step.message_id(), Some(""));
        assert_eq!(
            counts(&step),
            [
                Some(0),
                Some(1),
                Some(2),
                Some(3),
                Some(4),
                None,
                Some(6),
                Some(7)
            ]
        );
        row.message_id = None;
        row.cache_write = Some(u64::from(u32::MAX));
        row.view_version = Some(u64::MAX);
        let step = Step::test_row(row);
        assert_eq!(step.step_ref(), "ref\0réf");
        assert_eq!(step.message_id(), None);
        assert_eq!(
            counts(&step),
            [
                Some(0),
                Some(u64::from(u32::MAX)),
                Some(2),
                Some(3),
                Some(4),
                None,
                Some(6),
                Some(u64::MAX)
            ]
        );
    }

    /// Two steps of one OpenCode 2 session on Thalamus, as Astrocyte serves
    /// them: each once from the runner's step events (harness
    /// `opencode2`) and once from the harness's files (harness `opencode`),
    /// with different verdicts.
    #[test]
    fn a_step_under_two_harness_names_is_one_step_of_its_session() {
        let row = |harness: &str,
                   source: &str,
                   step: &str,
                   read: Option<u64>,
                   verdict: &str,
                   cursor: &str| {
            serde_json::json!({
                "cache_read": read, "cache_write": 6548, "cursor": cursor,
                "finish": "tool-calls", "harness": harness, "input": 2,
                "model": "claude-opus-5-5", "occurred_at_ms": if step == "a" { 1_794_146_386_462u64 } else { 1_794_146_389_649 },
                "output": 195, "prompt": if step == "a" { 305_812u64 } else { 312_358 },
                "prompt_dropped": false, "provider": "anthropic", "reasoning": 0,
                "retention": 1.0, "session": "ses_example_call_view",
                "source": source, "step_ref": format!("msg_{step}"), "verdict": verdict
            })
        };
        let reply: ReadReply = serde_json::from_value(serde_json::json!({
            "rows": [
                row("opencode2", "runner", "a", None, "unknown", "c402621"),
                row("opencode2", "runner", "b", Some(305_808), "bust", "c402622"),
                row("opencode", "file", "a", Some(0), "full_bust", "c402628"),
                row("opencode", "file", "b", Some(305_808), "stable", "c402629"),
            ],
            "through": "c402629"
        }))
        .unwrap();
        let summary = summary_of([reply]);
        assert_eq!(
            summary.sessions.len(),
            1,
            "one session, whatever the harness"
        );
        let health: Vec<Health> = summary.sessions[0].bars.iter().map(|b| b.health).collect();
        assert_eq!(health, [Health::FullBust, Health::Stable]);
        assert_eq!(summary.sessions[0].harness, "opencode");

        // A runner's announcement that reaches the feed after the recorded
        // copy still doesn't replace it.
        let pages = [
            ("opencode", "file", "stable", "c402629"),
            ("opencode2", "runner", "bust", "c402640"),
        ]
        .map(|(harness, source, verdict, cursor)| {
            serde_json::from_value::<ReadReply>(serde_json::json!({
                "rows": [row(harness, source, "b", Some(305_808), verdict, cursor)],
                "through": cursor
            }))
            .unwrap()
        });
        let summary = summary_of(pages);
        let health: Vec<Health> = summary.sessions[0].bars.iter().map(|b| b.health).collect();
        assert_eq!(health, [Health::Stable], "the recorded copy stays");
    }

    #[test]
    fn sessions_group_their_steps_and_put_the_latest_first() {
        let summary = summary_of([page()]);
        let sessions = &summary.sessions;
        assert_eq!(sessions.len(), 5);
        assert_eq!(
            sessions[0].session, "ses_ex_e",
            "the kimi step is the newest"
        );
        let a = sessions.iter().find(|s| s.session == "ses_ex_a").unwrap();
        assert_eq!(a.bars.len(), 2);
        assert!(a.bars.windows(2).all(|w| w[0].at_ms <= w[1].at_ms));
        assert_eq!(
            sessions.iter().map(|s| s.bars.len()).sum::<usize>(),
            7,
            "the step sent twice counts once"
        );
        assert!(
            sessions
                .iter()
                .all(|s| s.bars.windows(2).all(|w| w[0].at_ms <= w[1].at_ms))
        );
    }

    /// A request whose reply came back empty reaches the feed from Pi as a
    /// step of 0/0/0 judged a full bust; it reported no usage, so the chart,
    /// its busts and its rate leave it out, and the steps around it stay.
    #[test]
    fn a_step_that_reported_no_usage_is_left_out() {
        let row = |step: &str, at: u64, tokens: u64, verdict: &str, cursor: &str| {
            serde_json::json!({
                "cache_read": tokens, "cache_write": 0, "cursor": cursor,
                "finish": "stop", "harness": "pi", "input": 0,
                "model": "claude-opus-5-5", "occurred_at_ms": at,
                "output": 0, "prompt": tokens, "prompt_dropped": tokens == 0,
                "provider": "anthropic", "retention": 1.0,
                "session": "019e8905", "source": "file",
                "step_ref": step, "verdict": verdict
            })
        };
        let reply: ReadReply = serde_json::from_value(serde_json::json!({
            "rows": [
                row("a", 1_000, 437_000, "stable", "c1"),
                row("empty", 2_000, 0, "full_bust", "c2"),
                row("b", 3_000, 438_000, "stable", "c3"),
            ],
            "through": "c3"
        }))
        .unwrap();
        let summary = summary_of([reply]);
        let bars = &summary.sessions[0].bars;
        assert_eq!(
            bars.iter().map(|b| b.prompt).collect::<Vec<_>>(),
            [437_000, 438_000]
        );
        assert!(
            bars.iter().all(|b| !b.bust() && b.share() == Some(1.0)),
            "no false bust"
        );
    }

    /// A busy computer's feed holds a day of steps, and a read with one new
    /// step reshapes that step's session alone: the other sessions are the
    /// ones the summary held before, not copies.
    #[test]
    fn a_read_reshapes_only_the_sessions_it_brought_steps_for() {
        let mut steps = held([page()]);
        let before = steps.summary.clone();
        let mut row: serde_json::Value =
            serde_json::from_str(fixture!("usage-steps-v1/row-message-id.json")).unwrap();
        row["session"] = "ses_ex_a".into();
        row["step_ref"] = "a_new_step".into();
        row["occurred_at_ms"] = (before.sessions[0].last_at() + 1).into();
        let reply: ReadReply =
            serde_json::from_value(serde_json::json!({"rows": [row], "through": "c9"})).unwrap();
        let after = steps.apply(Event::Reply(reply)).expect("caught up");
        assert_eq!(after.sessions[0].session, "ses_ex_a", "now the newest");
        assert_eq!(after.sessions[0].bars.len(), 3);
        for session in after.sessions.iter().filter(|s| s.session != "ses_ex_a") {
            let old = before
                .sessions
                .iter()
                .find(|s| s.session == session.session)
                .unwrap();
            assert!(
                Arc::ptr_eq(session, old),
                "{} was shaped again for another session's step",
                session.session
            );
        }
        assert_eq!(
            after.sessions[0].bars.last().unwrap().step.step_ref(),
            "a_new_step"
        );
    }

    /// Steps more than a day older than the newest held are forgotten, and a
    /// session left with none drops out, so a window open for days holds
    /// one day of steps.
    #[test]
    fn steps_a_day_older_than_the_newest_are_forgotten() {
        let row = |session: &str, step: &str, at: u64| {
            serde_json::json!({
                "cursor": format!("c{at}"), "harness": "pi", "session": session,
                "step_ref": step, "source": "file", "occurred_at_ms": at,
                "prompt": 100, "cache_read": 90, "verdict": "stable",
                "prompt_dropped": false
            })
        };
        let reply = |rows: Vec<serde_json::Value>| -> ReadReply {
            serde_json::from_value(serde_json::json!({"rows": rows, "through": "c"})).unwrap()
        };
        let start = 1_000_000_000_000;
        let mut steps = held([reply(vec![
            row("old", "a", start),
            row("kept", "b", start + 1000),
        ])]);
        assert_eq!(steps.len(), 2);
        let summary = steps
            .apply(Event::Reply(reply(vec![row(
                "kept",
                "c",
                start + KEPT_FOR_MS + 500,
            )])))
            .unwrap();
        assert_eq!(steps.len(), 2, "the day-old step stayed");
        assert_eq!(
            summary
                .sessions
                .iter()
                .map(|s| s.session.as_str())
                .collect::<Vec<_>>(),
            ["kept"]
        );
        assert_eq!(steps.session_rows("old").count(), 0);
        assert_eq!(steps.session_rows("kept").count(), 2);
    }
}

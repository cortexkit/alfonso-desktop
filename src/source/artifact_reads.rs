//! The artifacts and reviews in sight. An Alfonso's own list has no watch
//! from the module, so it is read again on a timer while it shows.
//!
//! The Artifacts place reads the scopes each window's plan names
//! ([`alfonso_core::artifacts_list::plan`]), each list once however many
//! windows show it, and no more than [`artifacts::MAX_READS`] at once from
//! this computer; the rest wait their turn in core's record of what is in
//! sight, never as tasks started ahead. A read of a list that leaves sight
//! is stopped, and what it answers is dropped.
//!
//! While one list is in sight, its own pair of watches keeps its first page
//! current, with timed reads while a watch is down. While several are, one
//! pair of watches of the unrestricted list stands for them all: what it
//! shows is never taken for their rows, only as a sign that they may have
//! changed, and each is also read again on the timer, since a change below
//! that list's first page shows nowhere in it ([`artifacts::place_watch`]).
//! When the place goes from one to the other, the pair held before is closed
//! and the next subscribes only once it has finished ([`pairs`]). All of it
//! runs only while a list is in sight in a live window.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use alfonso_core::model::Source;
use alfonso_core::wire::SnapshotEvent;
use alfonso_core::wire::artifacts::{
    self, Changes, Fetch, LIST_WATCH_OPS, ListAction, PlaceAnswers, PlaceWatch, REREAD, Scope,
    Start, place_watch,
};
use alfonso_core::wire::conn::Conn;
use rune::Tx;
use subc_client_rs::SubcConsumer;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::AbortHandle;

use super::{Data, Live, Out};
use crate::shared_clock::Now;
use crate::shown::Shown;
use crate::state::{App, Which};
use crate::views::Component;

mod pairs;
#[cfg(test)]
tests_in! { source: mod tests; }

fn due(data: &Data, shown: &HashSet<String>) -> Vec<(String, Fetch)> {
    shown
        .iter()
        .filter_map(|agent| Some((agent.clone(), data.artifacts.read_request(agent)?)))
        .collect()
}

/// The key of the place's list while a pane shows it on a live window: an
/// Artifacts pane in no group, in the view showing. A union of scopes is
/// named by its own key, which is never read itself ([`places_in_sight`]).
pub(crate) fn place_shown(s: &App, which: impl Which) -> Option<String> {
    if s.model.source != Source::Live {
        return None;
    }
    let root = &s.view_of(which).root;
    s.shown_panes(which)
        .iter()
        .any(|(pane, component)| {
            *component == Component::Artifacts && root.group_of(*pane).is_none()
        })
        .then(|| crate::panes::artifacts::place_key(s, which))
}

/// The key of each list the place lists shown in any window read, once even
/// when two windows, or two choices of one window, read the same list.
pub(crate) fn places_in_sight(s: &App) -> HashSet<String> {
    let facts = crate::panes::artifacts::facts(s);
    s.windows
        .ids()
        .into_iter()
        .filter_map(|window| {
            place_shown(s, window)
                .map(|key| [key, crate::panes::artifacts::drawn_place_key(s, window)])
        })
        .flatten()
        .filter_map(|key| alfonso_core::artifacts_list::plan_of_key(&key, &facts))
        .flat_map(|plan| plan.keys().collect::<Vec<_>>())
        .collect()
}

pub(super) fn opening_list() -> String {
    Scope::default().key()
}

/// What runs each of the place's reads under way on this computer, by the
/// read's number, so that a read let go can be stopped.
type Running = Arc<Mutex<HashMap<u64, AbortHandle>>>;

/// The place lists' watches and reads, and when the watches are next
/// renewed.
#[derive(Default)]
pub(super) struct Driver {
    /// The keys of the lists some window shows. A change the unrestricted
    /// list shows makes due again the lists here.
    demand: Arc<Mutex<HashSet<String>>>,
    /// The key of the one list in sight, whose own pair of watches is
    /// wanted. A hint from a list's watch starts a read only while that
    /// list is this one.
    watched: Arc<Mutex<Option<String>>>,
    /// The pair of watches held now.
    pairs: pairs::Pairs,
    /// The hint reads the one list's pair asked for, stopped with it.
    hint_reads: HintReads,
    running: Running,
    /// When the watches are next told they are still wanted, on the clock
    /// all windows share.
    renew_at: Option<f64>,
}

/// Reads the place's list as `start` asks, from this computer, and sends
/// the answer into the list's arrival queue through `answers`, behind the
/// watch notices that came before it. It is taken only if the read is
/// still the list's when the queue reaches it.
fn start_read(
    runtime: &tokio::runtime::Handle,
    consumer: Arc<SubcConsumer>,
    answers: PlaceAnswers,
    running: &Running,
    start: Start,
) {
    let Start { key, ticket, fetch } = start;
    let task = runtime.spawn(async move {
        let result = artifacts::fetch_list(Conn::Here(consumer), &key, fetch).await;
        answers.send(ticket, result);
    });
    let mut running = running.lock().expect("place reads");
    running.retain(|_, task| !task.is_finished());
    running.insert(ticket, task.abort_handle());
}

/// Stops the reads numbered `gone`.
fn stop_reads(running: &Running, gone: &[u64]) {
    if gone.is_empty() {
        return;
    }
    let mut running = running.lock().expect("place reads");
    for ticket in gone {
        if let Some(task) = running.remove(ticket) {
            task.abort();
        }
    }
}

impl Data {
    pub(crate) fn apply_artifact_page(
        &mut self,
        key: &str,
        fresh: bool,
        result: Result<artifacts::Page, String>,
        waiting: &[String],
    ) {
        crate::shown::Shown::apply(&mut self.artifacts, |held| {
            held.apply_page(key, fresh, result, waiting)
        });
    }

    pub(crate) fn apply_artifact_event(
        &mut self,
        key: &str,
        event: SnapshotEvent<artifacts::Page>,
        waiting: &[String],
    ) -> Option<ListAction> {
        let mut follow = None;
        crate::shown::Shown::apply(&mut self.artifacts, |held| {
            let (action, changed) = held.apply_event(key, event, waiting);
            follow = action;
            changed
        });
        follow
    }

    /// The asks still waiting on the person, whose reviews stay out of the
    /// artifact lists.
    fn waiting_asks(&self) -> Vec<String> {
        self.asks
            .waiting()
            .iter()
            .map(|pending| pending.ask.id.clone())
            .collect()
    }
}

/// What runs each read the one list's watches asked for with a hint, so
/// that closing their pair stops them.
type HintReads = Arc<Mutex<Vec<AbortHandle>>>;

/// The body of the one list in sight's own pair of watches: both watch the
/// list's scope and send what they show into its arrival queue, `queue`.
fn list_pair(
    consumer: &Arc<SubcConsumer>,
    scope: &Scope,
    (queue, hint_reads): (UnboundedSender<SnapshotEvent<artifacts::Page>>, HintReads),
    opening: &pairs::Opening,
) -> (pairs::Body, pairs::Stopped) {
    let [files, reviews] = LIST_WATCH_OPS.map(|op| {
        artifacts::watch_list(
            consumer.clone(),
            scope.clone(),
            op,
            opening.wanted.clone(),
            queue.clone(),
        )
    });
    let body = Box::pin(async move {
        tokio::join!(files, reviews);
    });
    (body, list_stopped(queue, hint_reads))
}

/// What runs once the one list's pair is closed. The reads its hints asked
/// for stop. Its watches, dropped before they could say they stopped, are
/// said to have, behind everything they sent: the list then counts as
/// unwatched and is read on the timer, and an answer a hint read already
/// sent is dropped when it lands.
fn list_stopped(
    queue: UnboundedSender<SnapshotEvent<artifacts::Page>>,
    hint_reads: HintReads,
) -> pairs::Stopped {
    Box::new(move || {
        for read in hint_reads.lock().expect("hint reads").drain(..) {
            read.abort();
        }
        for op in LIST_WATCH_OPS {
            let _ = queue.send(SnapshotEvent::WatchStopped(op));
        }
    })
}

/// The body of the unrestricted list's pair, which stands for several lists
/// in sight. A change either watch shows makes every list in `demand` due
/// again; what they show is never taken for any list's rows. A change that
/// lands once the pair is closed, so that `current` is no longer its
/// number, asks for nothing. Nothing need be done when it closes.
fn changes_pair(
    consumer: &Arc<SubcConsumer>,
    out: Out,
    (demand, current): (Arc<Mutex<HashSet<String>>>, Arc<AtomicU64>),
    opening: &pairs::Opening,
) -> (pairs::Body, pairs::Stopped) {
    let number = opening.number;
    let (send, mut notices) = tokio::sync::mpsc::unbounded_channel();
    let [files, reviews] = LIST_WATCH_OPS.map(|op| {
        artifacts::watch_list(
            consumer.clone(),
            Scope::default(),
            op,
            opening.wanted.clone(),
            send.clone(),
        )
    });
    drop(send);
    let forward = async move {
        let mut changes = Changes::default();
        while let Some(event) = notices.recv().await {
            if !changes.changed(&event) {
                continue;
            }
            let (demand, current) = (demand.clone(), current.clone());
            let applied = out.change(move |data| {
                if current.load(Ordering::Relaxed) != number {
                    return;
                }
                let keys = demand.lock().expect("place demand").clone();
                Shown::quiet(&mut data.artifacts).read_again_of(&keys);
            });
            if !applied {
                break;
            }
        }
    };
    let body = Box::pin(async move {
        tokio::join!(files, reviews, forward);
    });
    (body, Box::new(|| {}))
}

impl Live {
    /// Records which place lists some window shows, before the watches'
    /// notices are taken: a hint that came just before its list stopped
    /// being the one list in sight starts no read of it.
    pub(crate) fn set_place_demand(&mut self, shown: &HashSet<String>) {
        let driver = &mut self.artifact_reads;
        let watched = match place_watch(shown) {
            Some(PlaceWatch::List(key)) => Some(key),
            _ => None,
        };
        let mut held = driver.watched.lock().expect("watched list");
        if *held != watched {
            *held = watched;
        }
        drop(held);
        let mut current = driver.demand.lock().expect("place demand");
        if &*current == shown {
            return;
        }
        current.clone_from(shown);
        driver.renew_at = None;
    }

    /// Keeps every shown place list current, and reads the next page for
    /// the lists the person asked to see more of and still shows. The reads
    /// of lists no window shows any more are stopped, and so are the
    /// watches that kept them current.
    pub(crate) fn read_place_artifacts(
        &mut self,
        data: &mut Data,
        shown: &HashSet<String>,
        more: &HashSet<String>,
        now: Now,
        tx: &mut Tx,
    ) {
        self.set_place_demand(shown);
        use super::first_reads::Place::Artifacts;
        let opening = opening_list();
        let mut wanted = shown.clone();
        if data.first_reads.wants(Artifacts)
            && !data
                .artifacts
                .by_agent
                .get(&opening)
                .is_some_and(|list| list.read)
        {
            if data.first_reads.needs_call(Artifacts) {
                // The opening read retries on its own pause, not the longer
                // interval for refreshing a list someone is looking at.
                Shown::quiet(&mut data.artifacts).read_again_of([&opening]);
            }
            wanted.insert(opening.clone());
        }
        let gone = Shown::quiet(&mut data.artifacts).place_demand(&wanted);
        stop_reads(&self.artifact_reads.running, &gone);
        let Some(consumer) = self.consumer.get().cloned() else {
            // No pair opens without a connection.
            self.artifact_reads.pairs.close();
            return;
        };
        for key in &wanted {
            self.place_queue(data, key, &consumer);
        }
        self.follow_place_watch(data, shown, &consumer);
        Shown::quiet(&mut data.artifacts).place_more(more);
        let mut starts = Vec::new();
        Shown::apply(&mut data.artifacts, |held| {
            starts = held.place_starts();
            !starts.is_empty()
        });
        if starts.iter().any(|start| shown.contains(&start.key)) {
            // Core measures from the start of the read; if it hasn't
            // answered by then, the answer itself wakes the window.
            tx.wake_after(REREAD);
        }
        let runtime = self.runtime.handle().clone();
        for start in starts {
            if start.key == opening {
                data.first_reads.asked(Artifacts);
            }
            // `place_queue` made the queue of every list in sight above.
            let answers = data
                .artifacts
                .place_answers(&start.key)
                .expect("each list in sight has its arrival queue");
            start_read(
                &runtime,
                consumer.clone(),
                answers,
                &self.artifact_reads.running,
                start,
            );
        }
        // A window at rest draws no frame. One timed poll is enough to renew
        // the watches held.
        let now = now.seconds();
        if !shown.is_empty() && self.artifact_reads.renew_at.is_none_or(|at| at <= now) {
            self.artifact_reads.renew_at = Some(now + REREAD.as_secs_f64());
            tx.wake_after(REREAD);
        }
    }

    /// Holds the pair of watches the lists in sight call for
    /// ([`place_watch`]), renewing it, or closing the pair held and opening
    /// the one called for once the old one has finished. With no list in
    /// sight, none is held.
    fn follow_place_watch(
        &mut self,
        data: &Data,
        shown: &HashSet<String>,
        consumer: &Arc<SubcConsumer>,
    ) {
        let runtime = self.runtime.handle().clone();
        let driver = &mut self.artifact_reads;
        let wanted = match place_watch(shown) {
            Some(PlaceWatch::List(key)) => Scope::of_key(&key).and_then(|scope| {
                let watch = &Shown::peek(&data.artifacts).by_agent.get(&key)?.watches[0];
                let queue = (!watch.needs_receiver()).then(|| watch.sender())?;
                Some((PlaceWatch::List(key), Some((scope, queue))))
            }),
            Some(PlaceWatch::Changes) => Some((PlaceWatch::Changes, None)),
            None => None,
        };
        let Some((watch, list)) = wanted else {
            driver.pairs.close();
            return;
        };
        let (out, demand, current, hint_reads) = (
            self.out.clone(),
            driver.demand.clone(),
            driver.pairs.current(),
            driver.hint_reads.clone(),
        );
        driver
            .pairs
            .follow(&runtime, watch, |_, opening| match list {
                Some((scope, queue)) => list_pair(consumer, &scope, (queue, hint_reads), opening),
                None => changes_pair(consumer, out, (demand, current), opening),
            });
    }

    /// Makes the arrival queue of the place's list `key`, once for the
    /// list's life: its reads' answers and its watches' notices are taken
    /// from it in the order they came.
    fn place_queue(&mut self, data: &mut Data, key: &str, consumer: &Arc<SubcConsumer>) {
        // A place's listing is made once, as a write. After that its arrival
        // queue and its two watches (their receiver, when they were last
        // wanted, their leases) are bookkeeping no draw reads: the artifact
        // panes read the listing's pages, never its watches. So they are
        // borrowed quietly, and the listing's cell is written only by a read
        // or an arrival that changes what it holds.
        let artifacts = if data.artifacts.by_agent.contains_key(key) {
            Shown::quiet(&mut data.artifacts)
        } else {
            &mut *data.artifacts
        };
        let Some(mut incoming) = artifacts.receiver(key) else {
            return;
        };
        // Only a list's own pair sends hints, and only a scope has one.
        let scope = Scope::of_key(key);
        let out = self.out.clone();
        let watched = self.artifact_reads.watched.clone();
        let running = self.artifact_reads.running.clone();
        let hint_reads = self.artifact_reads.hint_reads.clone();
        let runtime = self.runtime.handle().clone();
        let (key, consumer) = (key.to_owned(), consumer.clone());
        self.runtime.spawn(async move {
            while let Some(event) = incoming.recv().await {
                let (key, scope, consumer, runtime, watched, running, hint_reads) = (
                    key.clone(),
                    scope.clone(),
                    consumer.clone(),
                    runtime.clone(),
                    watched.clone(),
                    running.clone(),
                    hint_reads.clone(),
                );
                let applied = out.change(move |data| {
                    // A hint from the list's own watches starts a read only
                    // while this list is the one list in sight, whose own
                    // two watches are wanted. A hint those watches sent
                    // before they closed, or before the list left sight,
                    // asks for nothing.
                    if matches!(event, SnapshotEvent::Hint(..))
                        && watched.lock().expect("watched list").as_deref() != Some(key.as_str())
                    {
                        return;
                    }
                    let waiting = data.waiting_asks();
                    let read = matches!(event, SnapshotEvent::Read(_));
                    let follow = data.apply_artifact_event(&key, event, &waiting);
                    if read
                        && key == opening_list()
                        && let Some(list) = data.artifacts.by_agent.get(&key)
                        && !list.read
                        && list.failed.is_some()
                    {
                        data.first_reads
                            .answered(super::first_reads::Place::Artifacts, false);
                    }
                    match follow {
                        Some(ListAction::Refresh(fetch)) => {
                            // The list's watch changed its first page while
                            // more pages were loaded: they are read again,
                            // taking a turn as any read does. With no turn
                            // free they wait for the watch's next change or
                            // the timed read.
                            let mut start = None;
                            Shown::apply(&mut data.artifacts, |held| {
                                start = held.place_start(&key, fetch);
                                start.is_some()
                            });
                            let answers = data.artifacts.place_answers(&key);
                            if let (Some(start), Some(answers)) = (start, answers) {
                                start_read(&runtime, consumer, answers, &running, start);
                            }
                        }
                        Some(ListAction::Hint(op, ask)) => {
                            let Some((scope, answers)) =
                                scope.zip(data.artifacts.place_answers(&key))
                            else {
                                return;
                            };
                            // The answer carries the read's number, so it is
                            // taken only while that read is still the list's.
                            let read = runtime.spawn(async move {
                                let result =
                                    artifacts::fetch_hint(&Conn::Here(consumer), &scope, op).await;
                                answers.send_hint(op, ask, result);
                            });
                            let mut held = hint_reads.lock().expect("hint reads");
                            held.retain(|read| !read.is_finished());
                            held.push(read.abort_handle());
                        }
                        None => {}
                    }
                });
                if !applied {
                    break;
                }
            }
        });
    }

    pub fn read_artifacts(&self, data: &mut Data, shown: &HashSet<String>) {
        let Some(consumer) = self.consumer.get() else {
            return;
        };
        for (agent, fetch) in due(data, shown) {
            data.artifacts.begin(&agent, &fetch);
            // Core measures from the start of the read. If it hasn't answered
            // by then, the answer itself wakes the window to try again.
            self.wake_in(REREAD);
            let (consumer, out) = (consumer.clone(), self.out.clone());
            let call = self.runtime.spawn({
                let agent = agent.clone();
                async move { artifacts::fetch_list(Conn::Here(consumer), &agent, fetch).await }
            });
            self.runtime.spawn(async move {
                let result = call
                    .await
                    .unwrap_or_else(|error| Err(format!("The read stopped: {error}")));
                out.change(move |data| {
                    let waiting = data.waiting_asks();
                    data.apply_artifact_page(&agent, true, result, &waiting);
                });
            });
        }
    }
}

#[cfg(test)]
pub(crate) type PlaceCalls = Box<dyn FnMut(&mut Data, &str, Fetch)>;

/// Reads the place's lists in sight, `shown`, through a test's stand-in
/// connection, by the same turns a live window takes. The stand-in answers
/// a read by applying its pages, at once or later; a read it leaves
/// unanswered keeps its turn until it is answered or its list leaves sight.
#[cfg(test)]
pub(crate) fn replay_place_reads(s: &mut App, shown: &HashSet<String>) {
    if s.panes.artifacts.place_calls.is_none() {
        return;
    }
    let held = Shown::quiet(&mut s.panes.artifacts);
    let more = held.take_more();
    let lists = Shown::quiet(&mut s.data.artifacts);
    let gone = lists.place_demand(shown);
    held.waiting.retain(|start| !gone.contains(&start.ticket));
    // A read the stand-in, or the test, has answered since ends its turn.
    held.waiting.retain(|start| {
        let answered = !lists.reading(&start.key);
        if answered {
            lists.place_finish(&start.key, start.ticket);
        }
        !answered
    });
    lists.place_more(&more);
    let mut starts = Vec::new();
    Shown::apply(&mut s.data.artifacts, |held| {
        starts = held.place_starts();
        !starts.is_empty()
    });
    for start in starts {
        let call = Shown::quiet(&mut s.panes.artifacts)
            .place_calls
            .as_mut()
            .expect("the stand-in connection");
        call(&mut s.data, &start.key, start.fetch.clone());
        if s.data.artifacts.reading(&start.key) {
            Shown::quiet(&mut s.panes.artifacts).waiting.push(start);
        } else {
            Shown::quiet(&mut s.data.artifacts).place_finish(&start.key, start.ticket);
        }
    }
}

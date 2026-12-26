//! Stored step reads for the home sessions shown in Alfonso Cache panes,
//! and the step feeds of the paired computers that hold such an Alfonso.
//!
//! Each computer's Astrocyte holds only the steps made on that computer. An
//! Alfonso read from a paired computer has its stored steps read over its
//! binding, and its new steps come from that computer's own step feed: one
//! feed per computer, followed from when a Cache pane of one of its Alfonsos
//! comes into sight until no page has one. This computer's steps are never
//! joined to such an Alfonso.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use alfonso_core::panes::cache::{self, not_yet};
use alfonso_core::wire::{
    bindings::{BindingState, Computer},
    conn::{Conn, PairedLink},
    residence::Residences,
    steps::{
        self, FeedState, Steps,
        history::{History, Loaded, Read, Refusal, Reply, Session},
    },
};
use tokio::task::AbortHandle;

use super::reach::Away;
use super::{Data, Live};
use crate::{
    panes::cache::{let_go, wants_older},
    shown::{Change, Shown, ShownBy},
    state::App,
    views::{Component, NodeView as _},
};

pub(super) type Answer = (Read, Result<Reply, Refusal>);

#[cfg(test)]
pub(crate) type Calls = tokio::sync::mpsc::UnboundedSender<(Read, Vec<u8>)>;

#[cfg(test)]
impl super::Data {
    pub(crate) fn replay_cache_history(&mut self, read: Read, body: &[u8]) {
        self.cache_history_answers
            .push((read, alfonso_core::wire::steps::history::decode(body)));
    }
}

/// One paired computer's step feed: the link it is followed over, and the
/// steps it has sent.
pub(crate) struct Feed {
    link: Arc<dyn PairedLink>,
    /// Tells this feed from an earlier one of the same computer, so what
    /// the earlier one sent after it was let go is dropped.
    number: u64,
    task: AbortHandle,
    steps: Steps,
}

/// The step feeds of paired computers, by fingerprint.
#[derive(Default)]
pub(crate) struct Feeds {
    by_computer: HashMap<String, Feed>,
    last_number: u64,
}

impl Feeds {
    /// The steps the computer's feed sent over `link`, while the app
    /// follows it over that link.
    pub(crate) fn of(&self, fingerprint: &str, link: &Arc<dyn PairedLink>) -> Option<&Steps> {
        self.by_computer
            .get(fingerprint)
            .filter(|feed| Arc::ptr_eq(&feed.link, link))
            .map(|feed| &feed.steps)
    }

    /// The steps of the computer's last feed, also while the app has no link
    /// to that computer.
    pub(crate) fn last_of(&self, fingerprint: &str) -> Option<&Steps> {
        self.by_computer.get(fingerprint).map(|feed| &feed.steps)
    }

    /// The steps of every feed.
    pub(super) fn feeds(&self) -> impl Iterator<Item = &Steps> {
        self.by_computer.values().map(|feed| &feed.steps)
    }

    pub(super) fn feeds_mut(&mut self) -> impl Iterator<Item = &mut Steps> {
        self.by_computer.values_mut().map(|feed| &mut feed.steps)
    }

    /// Takes what feed `number` of the computer learned, unless that feed
    /// was let go. Returns whether it was taken.
    fn apply(&mut self, fingerprint: &str, number: u64, event: steps::Event) -> bool {
        match self.by_computer.get_mut(fingerprint) {
            Some(feed) if feed.number == number => {
                feed.steps.apply(event);
                true
            }
            _ => false,
        }
    }
}

/// The Alfonsos with a Cache pane on some window's page.
#[derive(Default)]
struct CachePanes {
    /// Those a person can see: their steps are read and their computers'
    /// feeds followed.
    in_sight: HashSet<String>,
    /// Those, and the ones on a page a quick session covers. Nothing is read
    /// or newly followed for a covered one, but what is held for it, on its
    /// way or already followed stays, so Back shows the pane as it was.
    held: HashSet<String>,
    /// Every Alfonso on some window's page, in whichever panes: the older
    /// steps read for one stay as long, also behind another tab.
    shown: HashSet<String>,
    /// Those in sight whose pane came near the oldest steps held.
    near_oldest: HashSet<String>,
}

impl CachePanes {
    fn of(s: &App) -> Self {
        let mut panes = Self::default();
        if s.sample() {
            return panes;
        }
        for window in s.windows.ids() {
            let root = &s.view_of(window).root;
            let covered = s.covered(window);
            for (pane, _) in root.panes() {
                if let Some((_, agent)) = root.pane_subject(pane) {
                    panes.shown.insert(agent.to_owned());
                }
            }
            for (pane, component) in s.shown_panes(window) {
                if component == Component::Cache
                    && let Some((_, agent)) = root.pane_subject(pane)
                {
                    if !covered {
                        panes.in_sight.insert(agent.to_owned());
                        if wants_older(s, window, pane, agent) {
                            panes.near_oldest.insert(agent.to_owned());
                        }
                    }
                    panes.held.insert(agent.to_owned());
                }
            }
        }
        panes
    }
}

fn home<'a>(
    residences: &'a Residences,
    agent: &str,
) -> Option<&'a alfonso_core::wire::residence::Session> {
    residences.rows.get(agent)?.residence.as_ref()
}

impl Data {
    pub(crate) fn cache_notice(&self, agent: &str) -> Option<&str> {
        ShownBy::of(&self.cache_notices, agent)
            .get(agent)
            .map(String::as_str)
    }

    /// What was read of the Alfonso's stored steps.
    pub(crate) fn loaded_steps(&self, agent: &str) -> Option<&Loaded> {
        self.stored_steps.held(agent)
    }

    /// The person asks again for the older steps that couldn't be read. The
    /// next poll reads them.
    pub(crate) fn retry_older_steps(&mut self, agent: &str) {
        Shown::apply(&mut self.stored_steps, |history| history.retry_older(agent));
    }

    /// The step feed of the paired computer the Alfonso is read from, while
    /// the app follows it over the Alfonso's link, or as it stood when that
    /// link was lost.
    pub(crate) fn remote_feed(&self, agent: &str) -> Option<&Steps> {
        let binding = match ShownBy::peek(&self.bindings).binding(agent) {
            BindingState::Bound(binding) => binding,
            BindingState::Waiting { fingerprint } => {
                return self.remote_steps.last_of(fingerprint);
            }
            BindingState::Undecided => return None,
        };
        let Computer::Paired { fingerprint, link } = &binding.computer else {
            return None;
        };
        self.remote_steps.of(fingerprint, link)
    }

    /// The session whose stored steps the Alfonso's Cache pane shows: its
    /// home as this computer's Prefrontal names it, or as its paired
    /// computer's sessions watch did last. None before its home is known.
    fn stored_home(&self, agent: &str) -> Option<Session> {
        match self.away(agent) {
            Some(Away::Waiting | Away::Paired) => {
                let (harness, session) = self.chat_of(agent)?;
                Session::for_chat(&harness, &session)
            }
            None => home(&self.residences, agent).and_then(Session::for_home),
        }
    }

    fn empty_cache_notice(&self, agent: &str) -> Option<String> {
        let reading = || Some(not_yet(&self.link, &FeedState::Reading));
        let (feed, session) = match self.away(agent) {
            Some(Away::Waiting | Away::Paired) => {
                // Nothing of it was read from its computer yet.
                let Some((harness, session)) = self.chat_of(agent) else {
                    return reading();
                };
                let feed = self
                    .remote_feed(agent)
                    .map_or(FeedState::Reading, |steps| steps.shown_state().clone());
                (feed, Session::for_chat(&harness, &session))
            }
            None => {
                let Some(home) = home(&self.residences, agent)
                    .filter(|home| home.session.as_ref().is_some_and(|id| !id.is_empty()))
                else {
                    return Some(self.no_session(agent));
                };
                (self.steps.shown_state().clone(), Session::for_home(home))
            }
        };
        cache::alfonso_empty_notice(
            &self.link,
            &feed,
            session.is_some(),
            session
                .as_ref()
                .and_then(|session| self.stored_steps.of(agent, session)),
        )
    }
}

/// A link or fleet answer can leave the notice unchanged. Publish only the
/// Alfonsos whose Cache pane would show different words.
pub(crate) fn refresh_notices(s: &mut App) {
    let notices: HashMap<_, _> = CachePanes::of(s)
        .held
        .into_iter()
        .filter_map(|agent| {
            s.data
                .empty_cache_notice(&agent)
                .map(|notice| (agent, notice))
        })
        .collect();
    ShownBy::apply(&mut s.data.cache_notices, |held| {
        let changed: Vec<_> = held
            .keys()
            .chain(notices.keys().filter(|agent| !held.contains_key(*agent)))
            .filter(|agent| held.get(*agent) != notices.get(*agent))
            .cloned()
            .collect();
        if !changed.is_empty() {
            *held = notices;
        }
        Change::Keys(changed)
    });
}

/// Follows the step feed of each paired computer that holds an Alfonso whose
/// Cache pane is in sight, over that Alfonso's link, and lets go of every
/// other feed: one over a link that another replaced, or of a computer none of
/// whose Alfonsos has a Cache pane on a page. A feed already followed goes on
/// while a quick session covers the page: a new one would start over from the
/// computer's whole list of steps.
fn follow_feeds(s: &mut App, panes: &CachePanes) {
    let bindings = ShownBy::peek(&s.data.bindings);
    let mut wanted = HashMap::new();
    // A computer whose link is lost keeps the steps its feed sent: they are
    // still what its charts show.
    let mut unreached = HashSet::new();
    for agent in &panes.held {
        if let BindingState::Bound(binding) = bindings.binding(agent)
            && let Computer::Paired { fingerprint, link } = &binding.computer
        {
            let name = s.data.holder_name(agent);
            let (_, held_name, in_sight) = wanted
                .entry(fingerprint.clone())
                .or_insert_with(|| (link.clone(), name.clone(), false));
            if held_name.is_none() {
                *held_name = name;
            }
            *in_sight |= panes.in_sight.contains(agent);
        } else if let BindingState::Waiting { fingerprint } = bindings.binding(agent) {
            unreached.insert(fingerprint.clone());
        }
    }
    let feeds = Shown::peek(&s.data.remote_steps);
    let keeps = |fingerprint: &str, feed: &Feed| match wanted.get(fingerprint) {
        Some((link, _, in_sight)) => Arc::ptr_eq(link, &feed.link) || !in_sight,
        None => unreached.contains(fingerprint),
    };
    let stale = feeds
        .by_computer
        .iter()
        .any(|(fingerprint, feed)| !keeps(fingerprint, feed));
    let missing: Vec<_> = wanted
        .iter()
        .filter(|(fingerprint, (link, _, in_sight))| {
            *in_sight && feeds.of(fingerprint, link).is_none()
        })
        .map(|(fingerprint, (link, name, _))| {
            let name = name
                .as_deref()
                .or_else(|| s.data.computer_label(fingerprint))
                .map(str::to_owned);
            (fingerprint.clone(), link.clone(), name)
        })
        .collect();
    if !stale && missing.is_empty() {
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    Shown::apply(&mut s.data.remote_steps, |feeds| {
        let mut before = HashMap::new();
        for (fingerprint, feed) in feeds
            .by_computer
            .extract_if(|fingerprint, feed| !keeps(fingerprint, feed))
        {
            feed.task.abort();
            before.insert(fingerprint, feed.steps);
        }
        for (fingerprint, link, name) in missing {
            feeds.last_number += 1;
            let number = feeds.last_number;
            let task = live.follow_steps_there(fingerprint.clone(), link.clone(), name, number);
            // A new link reads the feed from its start, and what the last one
            // sent stands until that is done.
            let mut steps = before.remove(&fingerprint).unwrap_or_default();
            if !steps.is_empty() {
                steps.receive(steps::Event::Restart);
            }
            feeds.by_computer.insert(
                fingerprint,
                Feed {
                    link,
                    number,
                    task,
                    steps,
                },
            );
        }
        true
    });
}

/// Settle queued answers only after checking what every window now shows and
/// where each Alfonso's home now is.
pub(crate) fn poll(s: &mut App) -> bool {
    let panes = CachePanes::of(s);
    follow_feeds(s, &panes);
    if !s.sample() {
        let_go(s, |agent| panes.shown.contains(agent));
    }
    let now = crate::gate::now(s);
    let data = &mut s.data;
    // Every Alfonso's home, worked out before the history is borrowed to
    // change it.
    let homes: HashMap<String, Session> = data
        .residences
        .rows
        .keys()
        .chain(data.read_elsewhere().keys())
        .chain(panes.held.iter())
        .filter_map(|agent| Some((agent.clone(), data.stored_home(agent)?)))
        .collect();
    let mut changed = false;
    let mut answered = Vec::new();
    Shown::apply(&mut data.stored_steps, |history| {
        let forgot = history.retain(|agent, session, pending| {
            (!pending || panes.held.contains(agent)) && homes.get(agent) == Some(session)
        }) | history.release_older(|agent| panes.shown.contains(agent));
        // A reply may be queued even though the window has already left the
        // pane or the session no longer matches the Alfonso's home.
        changed = std::mem::take(&mut data.cache_history_answers)
            .into_iter()
            .fold(forgot, |changed, (read, reply)| {
                answered.push(read.agent().to_owned());
                history.finish(read, reply) | changed
            });
        changed
    });
    let live = s.live.as_ref();
    // A first read that failed goes again after a pause: until it is
    // answered, the pane has only the steps made since the app opened.
    let again = &mut data.cache_history_again;
    for agent in answered {
        if Shown::peek(&data.stored_steps).failed(&agent) {
            again.failed(agent.clone(), now);
            if let (Some(live), Some(at)) = (live, again.pause_ends(&agent)) {
                live.wake_in(at.saturating_duration_since(now));
            }
        } else {
            again.answered(&agent);
        }
    }
    for agent in panes.in_sight {
        let Some(session) = homes.get(&agent).cloned() else {
            continue;
        };
        if data.cache_history_again.is_due(&agent, now) {
            data.cache_history_again.begin(&agent);
            Shown::quiet(&mut data.stored_steps).ask_again(&agent);
        }
        let older = if data.stored_steps.due(&agent) {
            false
        } else if panes.near_oldest.contains(&agent) && data.stored_steps.older_due(&agent) {
            true
        } else {
            continue;
        };
        #[cfg(test)]
        if let Some(call) = &data.cache_history_calls {
            let read = begin(&mut data.stored_steps, agent, session, older);
            let (_, _, body) = read.request();
            let _ = call.send((read, body));
            continue;
        }
        if let Some(live) = live {
            live.read_cache_history(data, agent, session, older);
        }
    }
    changed
}

/// Claims a read that is due: of a page of `older` steps, or of the newest.
fn begin(stored: &mut Shown<History>, agent: String, session: Session, older: bool) -> Read {
    let read = if older {
        stored.begin_older(&agent)
    } else {
        stored.begin(agent, session)
    };
    read.expect("the read is due")
}

impl Live {
    /// Reads the Alfonso's stored steps from the computer it is read from,
    /// the newest or a page of `older` ones.
    fn read_cache_history(&self, data: &mut Data, agent: String, session: Session, older: bool) {
        let Some(reached) = self.reach(data, &agent) else {
            return;
        };
        let read = begin(&mut data.stored_steps, agent, session, older);
        let (out, guard) = (self.out.clone(), reached.clone());
        self.spawn_reached(data, &reached, async move {
            let reply = read.fetch(&guard.conn).await;
            out.change(move |data| {
                // An answer over a binding since replaced is dropped; the
                // replacement forgot the read with the rest of the Alfonso.
                if guard.current(data) {
                    data.cache_history_answers.push((read, reply));
                }
            });
        });
    }

    /// Follows a paired computer's step feed over `link`, as feed `number`
    /// of that computer. Aborting the returned task ends the feed.
    fn follow_steps_there(
        &self,
        fingerprint: String,
        link: Arc<dyn PairedLink>,
        name: Option<String>,
        number: u64,
    ) -> AbortHandle {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let conn = Conn::Paired {
            fingerprint: fingerprint.clone(),
            link,
            name,
        };
        let task = self.runtime.spawn(steps::follower(conn, tx));
        let out = self.out.clone();
        // Ends when the feed's task does, which drops its sender.
        self.runtime.spawn(async move {
            while let Some(event) = rx.recv().await {
                let fingerprint = fingerprint.clone();
                if !out.change(move |data| {
                    Shown::apply(&mut data.remote_steps, |feeds| {
                        feeds.apply(&fingerprint, number, event)
                    });
                }) {
                    return;
                }
            }
        });
        task.abort_handle()
    }
}

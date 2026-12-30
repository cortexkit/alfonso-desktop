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

use super::reach::Away;
use super::step_feed::{self, Detail, Wanted};
use super::{Data, Live};
use crate::{
    panes::cache::{let_go, wants_older},
    shown::{Change, Shown, ShownBy},
    state::App,
    views::{Component, NodeView as _},
};
use alfonso_core::panes::cache::{self, not_yet};
use alfonso_core::wire::{
    bindings::{BindingState, Computer},
    conn::{Conn, PairedLink},
    residence::Residences,
    steps::{
        self, FeedState, Steps,
        current::Version,
        history::{Compact, Edge, History, Loaded, Read, Refusal, Reply, Session},
    },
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
    chart: step_feed::Chart,
    details: step_feed::Details,
    legacy: bool,
    followed_chart: bool,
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
            .filter(|feed| Arc::ptr_eq(&feed.link, link) && (feed.legacy || feed.followed_chart))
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
                let new_chart =
                    !feed.followed_chart && matches!(event, steps::Event::Strategy(Some(_)));
                feed.followed_chart |= new_chart;
                let changed = feed.steps.receive(event) || new_chart;
                feed.steps.publish().is_some() || changed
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
    details: HashMap<String, bool>,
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
                    if let Some(demand) = s
                        .windows
                        .get(window)
                        .panes
                        .cache
                        .demands
                        .borrow()
                        .get(&pane)
                        .filter(|demand| demand.key == agent && demand.details)
                    {
                        *panes.details.entry(agent.to_owned()).or_default() |= demand.full;
                    }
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
    pub(crate) fn set_step_log_details(&mut self, keys: &HashSet<(String, String)>) {
        self.step_feed.logs = keys
            .iter()
            .filter(|key| !self.chat_elsewhere(key))
            .filter_map(|(harness, id)| {
                Some((id.clone(), (Session::for_chat(harness, id)?, false)))
            })
            .collect();
    }

    fn cache_feed(&self, agent: &str) -> Option<&Steps> {
        if self.elsewhere(agent) {
            self.remote_feed(agent)
        } else {
            Some(&*self.steps)
        }
    }

    fn only_compact_steps(&self, agent: &str) -> bool {
        let feed = self.cache_feed(agent);
        let Some(feed) = feed.filter(|feed| feed.chart_version() == Some(Version::V1)) else {
            return false;
        };
        let home = self
            .chat_of(agent)
            .map(|(_, id)| id)
            .or_else(|| home(&self.residences, agent)?.session.clone());
        home.is_some_and(|id| feed.cache_scope(&id).is_none() && feed.before_compact(&id).is_none())
    }

    pub(crate) fn has_cache_bars(&self, agent: &str) -> bool {
        self.cache_feed(agent)
            .is_some_and(|feed| feed.chart_version() == Some(Version::V2))
    }

    fn offers_cache_bars(&self, agent: &str) -> bool {
        let feed = self.cache_feed(agent);
        feed.is_some_and(|feed| feed.offered_version() == Some(Version::V2))
            || !self.elsewhere(agent)
                && feed.is_none_or(|feed| feed.offered_compact().is_none())
                && self
                    .step_feed
                    .offer
                    .is_some_and(|(_, version)| version == Some(Version::V2))
    }

    pub(crate) fn compact_cache(&self, agent: &str) -> Option<&Compact> {
        self.stored_steps.compact(agent)
    }

    fn legacy_cache(&self, agent: &str) -> bool {
        if self.elsewhere(agent) {
            self.remote_feed(agent)
                .is_some_and(|feed| feed.offered_compact() == Some(false))
        } else {
            self.step_feed
                .offer
                .is_none_or(|(_, compact)| compact.is_none())
                || self.steps.offered_compact() == Some(false)
        }
    }

    /// How the Cache pane of `agent` has to draw, as of the last poll.
    pub(crate) fn cache_form(&self, agent: &str) -> Form {
        ShownBy::of(&self.cache_forms, agent)
            .get(agent)
            .copied()
            .unwrap_or_default()
    }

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
        if self.has_cache_bars(agent) && self.link.is_connected() && feed == FeedState::Live {
            return match self.compact_cache(agent).map(Compact::edge) {
                Some(Edge::First) => None,
                Some(Edge::Failed) => Some(cache::EdgeLine::Failed.words().to_owned()),
                _ => reading(),
            };
        }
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

/// A step, link or fleet answer can leave both unchanged. Publish only the
/// Fonsos whose Cache pane would show different words or be drawn another way.
pub(crate) fn refresh_notices(s: &mut App) {
    let held = CachePanes::of(s).held;
    let forms = held
        .iter()
        .map(|agent| {
            let form = Form {
                bars: s.data.has_cache_bars(agent),
                only_compact: s.data.only_compact_steps(agent),
            };
            (agent.clone(), form)
        })
        .collect();
    let notices = held
        .into_iter()
        .filter_map(|agent| {
            s.data
                .empty_cache_notice(&agent)
                .map(|notice| (agent, notice))
        })
        .collect();
    replace(&mut s.data.cache_forms, forms);
    replace(&mut s.data.cache_notices, notices);
}

/// Takes `now` in place of what is held, and tells only the panes whose own
/// entry changed.
fn replace<T: PartialEq>(cell: &mut ShownBy<String, HashMap<String, T>>, now: HashMap<String, T>) {
    ShownBy::apply(cell, |held| {
        let changed: Vec<_> = held
            .keys()
            .chain(now.keys().filter(|agent| !held.contains_key(*agent)))
            .filter(|agent| held.get(*agent) != now.get(*agent))
            .cloned()
            .collect();
        if !changed.is_empty() {
            *held = now;
        }
        Change::Keys(changed)
    });
}

/// What a Cache pane has to know of its Fonso's step feed before it draws.
/// Kept in a cell of its own: the feed changes with every step of any Fonso,
/// and this almost never.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Form {
    /// The feed sends whole bars, so the older ones come as bars, too.
    pub(crate) bars: bool,
    /// Only short steps came so far. They can't fill the table of turns.
    pub(crate) only_compact: bool,
}

#[derive(Default)]
struct Charts {
    wanted: Wanted,
    details: Detail,
}

/// A fleet card needs only bars. A visible Cache pane also needs the full
/// records of its chat, and an older paired computer only follows its feed
/// for a Cache pane. A covered pane keeps an existing read, but starts none.
fn follow_feeds(s: &mut App, panes: &CachePanes) {
    if s.sample() {
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let bindings = ShownBy::peek(&s.data.bindings);
    let elsewheres = s.data.read_elsewhere();
    let mut here = Charts::default();
    for (agent, residence) in &s.data.residences.rows {
        if elsewheres.contains_key(agent) {
            continue;
        }
        if let Some(home) = residence.residence.as_ref()
            && let Some(id) = home.session.as_ref().filter(|id| !id.is_empty())
        {
            here.wanted.sessions.insert(id.clone());
            if let Some(&full) = panes.details.get(agent)
                && let Some(detail) = Session::for_home(home)
            {
                here.details.insert(id.clone(), (detail, full));
            }
        }
    }
    let mut wanted: HashMap<_, (_, Charts, _)> = HashMap::new();
    let mut names = HashMap::new();
    let mut unreached = HashSet::new();
    for agent in elsewheres.keys().chain(
        panes
            .held
            .iter()
            .filter(|agent| !elsewheres.contains_key(*agent)),
    ) {
        if let BindingState::Bound(binding) = bindings.binding(agent)
            && let Computer::Paired { fingerprint, link } = &binding.computer
        {
            if let Some(name) = s.data.holder_name(agent) {
                names.entry(fingerprint.clone()).or_insert(name);
            }
            let (_, charts, in_sight) = wanted
                .entry(fingerprint.clone())
                .or_insert_with(|| (link.clone(), Charts::default(), false));
            if let Some((_, id)) = s.data.chat_of(agent).filter(|(_, id)| !id.is_empty()) {
                charts.wanted.sessions.insert(id.clone());
                if let Some(&full) = panes.details.get(agent)
                    && let Some(detail) = s.data.stored_home(agent)
                {
                    charts.details.insert(id, (detail, full));
                }
            }
            charts.wanted.legacy |= panes.held.contains(agent);
            *in_sight |= panes.in_sight.contains(agent);
        } else if let BindingState::Waiting { fingerprint } = bindings.binding(agent) {
            unreached.insert(fingerprint.clone());
        }
    }
    drop(elsewheres);
    step_feed::local(live, &mut s.data, here.wanted, here.details);
    for id in wanted.keys() {
        if !names.contains_key(id)
            && let Some(name) = s.data.computer_label(id)
        {
            names.insert(id.clone(), name.to_owned());
        }
    }
    Shown::apply(&mut s.data.remote_steps, |feeds| {
        let before = feeds.by_computer.len();
        feeds
            .by_computer
            .retain(|id, _| wanted.contains_key(id) || unreached.contains(id));
        let mut changed = feeds.by_computer.len() != before;
        for (fingerprint, (link, mut charts, in_sight)) in wanted {
            let conn = Conn::Paired {
                fingerprint: fingerprint.clone(),
                link: link.clone(),
                name: names.get(&fingerprint).cloned(),
            };
            let old = feeds.by_computer.get(&fingerprint);
            // A covered Cache pane does not make an older peer start a feed.
            charts.wanted.legacy &= in_sight || old.is_some_and(|feed| feed.legacy);
            if old.is_none_or(|feed| !Arc::ptr_eq(&feed.link, &link)) {
                let (steps, followed_chart) = feeds
                    .by_computer
                    .remove(&fingerprint)
                    .map(|feed| (feed.steps, feed.followed_chart))
                    .unwrap_or_default();
                feeds.last_number += 1;
                let number = feeds.last_number;
                let id = fingerprint.clone();
                let chart = live.chart(
                    conn.clone(),
                    charts.wanted.clone(),
                    step_feed::Offer::Paired {
                        link: link.clone(),
                        chart_held: followed_chart,
                    },
                    move |data, _, event| {
                        Shown::apply(&mut data.remote_steps, |feeds| {
                            feeds.apply(&id, number, event)
                        });
                    },
                );
                feeds.by_computer.insert(
                    fingerprint.clone(),
                    Feed {
                        link,
                        number,
                        chart,
                        legacy: charts.wanted.legacy,
                        followed_chart,
                        steps,
                        details: step_feed::Details::default(),
                    },
                );
                changed = true;
            }
            let feed = feeds
                .by_computer
                .get_mut(&fingerprint)
                .expect("following this computer");
            changed |= feed.legacy != charts.wanted.legacy;
            feed.legacy = charts.wanted.legacy;
            feed.chart.want(charts.wanted);
            if !feed.steps.is_compact() || feed.steps.offered_version() == Some(Version::V2) {
                charts.details.clear();
            }
            let number = feed.number;
            changed |= feed.details.follow(
                live,
                &conn,
                &mut feed.steps,
                charts.details,
                move |data, id, session, event| {
                    Shown::apply(&mut data.remote_steps, |feeds| {
                        let Some(feed) = feeds.by_computer.get_mut(&fingerprint) else {
                            return false;
                        };
                        feed.number == number
                            && feed.details.current(&session, id)
                            && feed.steps.receive_scope(session, event)
                    });
                },
            );
        }
        changed
    });
}

/// Settle queued answers only after checking what every window now shows and
/// where each Alfonso's home now is.
pub(crate) fn poll(s: &mut App) -> bool {
    let panes = CachePanes::of(s);
    let steps_before = (
        Shown::stamp(&s.data.steps),
        Shown::stamp(&s.data.remote_steps),
    );
    follow_feeds(s, &panes);
    let feeds_changed = steps_before
        != (
            Shown::stamp(&s.data.steps),
            Shown::stamp(&s.data.remote_steps),
        );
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
        }) | history.retain_compact(|agent, chat| {
            homes.get(agent).is_some_and(|home| home.session == chat)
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
        if !panes.details.contains_key(&agent) && !data.legacy_cache(&agent) {
            continue;
        }
        let Some(session) = homes.get(&agent).cloned() else {
            continue;
        };
        if data.offers_cache_bars(&agent) {
            if let Some(live) = live {
                let at_edge = panes.near_oldest.contains(&agent)
                    || data.compact_cache(&agent).is_none_or(Compact::is_empty)
                        && data.cache_feed(&agent).is_some_and(|feed| {
                            feed.chart_version() == Some(Version::V2)
                                && feed.session(&session.session).next().is_none()
                        });
                live.read_compact_cache_history(data, agent, session, at_edge);
            }
            continue;
        }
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
    changed || feeds_changed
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
    fn read_compact_cache_history(
        &self,
        data: &mut Data,
        agent: String,
        session: Session,
        at_edge: bool,
    ) {
        let Some(reached) = self.reach(data, &agent) else {
            return;
        };
        let mut read = None;
        Shown::apply(&mut data.stored_steps, |stored| {
            read = stored.begin_compact(agent, session, at_edge);
            read.is_some()
        });
        let Some(read) = read else { return };
        let (out, guard) = (self.out.clone(), reached.clone());
        self.spawn_reached(data, &reached, async move {
            let reply = read.fetch(&guard.conn).await;
            out.change(move |data| {
                if guard.current(data) {
                    let agent = read.agent.clone();
                    let refused = reply.version_refused();
                    let mut accepted = false;
                    Shown::apply(&mut data.stored_steps, |history| {
                        accepted = history.finish_compact(read, reply);
                        accepted
                    });
                    if refused && accepted && data.offers_cache_bars(&agent) {
                        if let Some(fingerprint) = guard.conn.paired_fingerprint()
                            && let Some(feed) = data.remote_steps.by_computer.get(fingerprint)
                        {
                            feed.chart.refuse_v2();
                        } else if !data.elsewhere(&agent) {
                            data.step_feed.refuse_v2();
                        }
                    }
                }
            });
        });
    }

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
}

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use alfonso_core::live::{board_change, details_change, work_change};
use alfonso_core::wire::{
    board,
    details::{self, List},
    head_model::Selection,
    transcript::Key,
};
use serde_json::Value;
use tokio::sync::oneshot;

use super::{Data, Live};
use crate::shown::{Shown, ShownBy};

/// The independent cursors that a details list can follow.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Page {
    Work(String, Option<&'static str>),
    ClosedAsks(String),
}

impl Page {
    pub(crate) fn agent(&self) -> &str {
        match self {
            Self::Work(agent, _) | Self::ClosedAsks(agent) => agent,
        }
    }

    fn list(&self) -> List {
        match self {
            Self::Work(..) => List::Work,
            Self::ClosedAsks(_) => List::ClosedAsks,
        }
    }

    pub(crate) fn request(&self, held: &details::AgentDetails) -> Option<Value> {
        match self {
            Self::Work(agent, kind) => held.more_request(agent, *kind),
            Self::ClosedAsks(agent) => held.asks_more_request(agent),
        }
    }

    fn begin(&self, held: &mut details::AgentDetails) {
        match self {
            Self::Work(agent, kind) => held.begin_more(agent, *kind),
            Self::ClosedAsks(agent) => held.begin_asks_more(agent),
        }
    }

    pub(crate) fn apply(&self, data: &mut Data, reply: Result<details::Read, (String, bool)>) {
        let mut wait = None;
        ShownBy::apply_key(&mut data.details, self.agent(), |held| {
            wait = match self {
                Self::Work(agent, kind) => held.apply_more(agent, *kind, reply),
                Self::ClosedAsks(agent) => held.apply_asks_more(agent, reply),
            };
            true
        });
        if let Some(wait) = wait {
            let pages = &mut *data.detail_pages;
            pages.retry.insert(self.clone(), pages.now() + wait);
        }
    }

    fn retry(&self, held: &mut details::AgentDetails) {
        match self {
            Self::Work(agent, kind) => held.retry_more(agent, *kind),
            Self::ClosedAsks(agent) => held.retry_asks_more(agent),
        }
    }
}

/// How long the older pages of a list stay once nothing draws from it: long
/// enough to look at something else and come back.
const KEPT_UNSHOWN: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(crate) struct Pages {
    retry: HashMap<Page, Instant>,
    /// Since when nothing has drawn from each list that holds older pages.
    unshown: HashMap<(String, List), Instant>,
    #[cfg(test)]
    pub(crate) at: Option<Instant>,
    #[cfg(test)]
    pub(crate) calls: Option<Vec<(Page, Value)>>,
}

impl Pages {
    fn now(&self) -> Instant {
        #[cfg(test)]
        if let Some(at) = self.at {
            return at;
        }
        Instant::now()
    }
}

/// Lets go of the older pages of each list nothing has drawn from for
/// [`KEPT_UNSHOWN`], where `shown` names those some window draws from now. It
/// sets no wake: a window that shows live data polls once a minute anyway.
/// Returns whether any list changed.
pub(crate) fn let_go_unshown(data: &mut Data, shown: &HashSet<(String, List)>) -> bool {
    let held: HashSet<(String, List)> = ShownBy::peek(&data.details)
        .older_lists()
        .map(|(agent, list)| (agent.to_owned(), list))
        .collect();
    // No draw reads how long a list has been out of sight.
    let pages = Shown::quiet(&mut data.detail_pages);
    let now = pages.now();
    pages
        .unshown
        .retain(|list, _| held.contains(list) && !shown.contains(list));
    let mut over = Vec::new();
    for list in held.into_iter().filter(|list| !shown.contains(list)) {
        let since = *pages.unshown.entry(list.clone()).or_insert(now);
        if now.saturating_duration_since(since) >= KEPT_UNSHOWN {
            over.push(list);
        }
    }
    let mut changed = false;
    for (agent, list) in over {
        let mut let_go = false;
        ShownBy::apply_key(&mut data.details, agent.as_str(), |held| {
            let_go = held.let_go_older(&agent, list);
            let_go
        });
        if let_go {
            let pages = Shown::quiet(&mut data.detail_pages);
            pages.unshown.remove(&(agent.clone(), list));
            pages
                .retry
                .retain(|page, _| page.agent() != agent || page.list() != list);
            changed = true;
        }
    }
    changed
}

/// Start only the page whose cursor was drawn near the bottom. A reply can
/// advance that cursor before the enlarged list has been measured again.
pub(crate) fn poll_pages(
    live: Option<&Live>,
    data: &mut Data,
    near: Vec<(Page, Value)>,
) -> (bool, Option<Duration>) {
    let connected = live.filter(|live| live.here_conn().is_some());
    #[cfg(test)]
    let recording = data.detail_pages.calls.is_some();
    #[cfg(not(test))]
    let recording = false;
    if connected.is_none() && !recording {
        return (false, None);
    }

    let mut changed = false;
    let now = data.detail_pages.now();
    // Pruned only when a retry is due: the retry table's cell is borrowed
    // mutably (a write) only then.
    if data.detail_pages.retry.values().any(|at| *at <= now) {
        data.detail_pages.retry.retain(|page, at| {
            if *at > now {
                return true;
            }
            ShownBy::apply_key(&mut data.details, page.agent(), |held| {
                page.retry(held);
                true
            });
            changed = true;
            false
        });
    }
    let next = data.detail_pages.retry.values().min().map(|at| *at - now);
    for (page, drawn) in near {
        let Some(params) = page
            .request(&data.details)
            .filter(|params| *params == drawn)
        else {
            continue;
        };
        let reached = connected.and_then(|live| Some((live, live.reach(data, page.agent())?)));
        if connected.is_some() && reached.is_none() {
            continue;
        }
        ShownBy::apply_key(&mut data.details, page.agent(), |held| {
            page.begin(held);
            true
        });
        // Draw the new read state before considering a further page, even
        // when the server returns the same cursor.
        changed = true;
        #[cfg(test)]
        if let Some(calls) = &mut data.detail_pages.calls {
            calls.push((page.clone(), params.clone()));
        }
        if let Some((live, reached)) = reached {
            let (guard, out) = (reached.clone(), live.out.clone());
            let work_page = matches!(page, Page::Work(..));
            let task = live.runtime.spawn(async move {
                if work_page {
                    details::read_work_page(&guard.conn, params).await
                } else {
                    details::read(&guard.conn, params).await
                }
            });
            let read = task.abort_handle();
            let guard = reached.clone();
            live.spawn_reached(data, &reached, async move {
                let result = task
                    .await
                    .unwrap_or_else(|error| Err((format!("The read stopped: {error}"), false)));
                out.change(move |data| {
                    if guard.current(data) {
                        if let Ok((read, _)) = &result {
                            note_parking_revisions(
                                data,
                                guard.conn.paired_fingerprint(),
                                &read.closed_asks,
                            );
                        }
                        page.apply(data, result);
                    }
                });
            });
            live.close_with(data, &reached, read);
        }
    }
    (changed, next)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Read {
    Board { agent: String, change: i64 },
    Details { agent: String, change: i64 },
}

/// A pane may redraw without anything changing in Prefrontal. Decide which
/// reads are due without touching the state that tracks them.
pub(super) fn due(data: &Data, shown: &HashSet<String>, now: Instant) -> Vec<Read> {
    let mut reads = Vec::new();
    for agent in shown {
        let row = data.residences.rows.get(agent);
        // The board belongs to the Alfonso and can be read without a session.
        let change = board_change(row);
        if data.boards.wants(agent, change) {
            reads.push(Read::Board {
                agent: agent.clone(),
                change,
            });
        }
        if data.chat_of(agent).is_none() {
            continue;
        }
        let change = details_change(row);
        if data.details.wants(agent, change) && data.details.may_read(agent, work_change(row), now)
        {
            reads.push(Read::Details {
                agent: agent.clone(),
                change,
            });
        }
    }
    reads
}

/// The details reads due for Alfonsos a page names without showing them,
/// such as a workspace's heads, whose persona the page says. They need only
/// their details, not their boards; one also shown is read with those.
pub(super) fn named_due(
    data: &Data,
    shown: &HashSet<String>,
    named: &HashSet<String>,
    now: Instant,
) -> Vec<Read> {
    named
        .iter()
        .filter(|agent| !shown.contains(*agent) && data.chat_of(agent).is_some())
        .filter_map(|agent| {
            let row = data.residences.rows.get(agent);
            let change = details_change(row);
            let due = data.details.wants(agent, change)
                && data.details.may_read(agent, work_change(row), now);
            due.then(|| Read::Details {
                agent: agent.clone(),
                change,
            })
        })
        .collect()
}

impl Data {
    pub(super) fn home_changed(
        &mut self,
        agent: &str,
        previous: Option<&Key>,
        current: Option<&Key>,
    ) {
        if previous != current {
            let running = previous.and_then(|chat| self.retired_chat_model(chat));
            ShownBy::apply_key(&mut self.details, agent, |held| match previous {
                Some(from) => held.leave_chat(agent, from, running),
                None => current.is_some_and(|chat| held.arrive_chat(agent, chat)),
            });
        }
    }

    pub(super) fn redirected_home(&mut self, agent: &str, from: &Key) {
        let running = self.retired_chat_model(from);
        ShownBy::apply_key(&mut self.details, agent, |held| {
            held.redirect_chat(agent, from, running)
        });
    }

    fn retired_chat_model(&self, chat: &Key) -> Option<Selection> {
        let now = self.chat_now(chat)?;
        // A saved choice could still be waiting on the old program. The
        // copied chat can report what was actually running there instead.
        if let Some(change) = &now.model_change {
            let running = &change.running;
            return Some(Selection {
                provider: running.provider.clone(),
                model: running.model.clone(),
                variant: running.variant.clone(),
                service_tier: running.service_tier.clone(),
            });
        }
        now.model.as_ref().map(|one| Selection {
            provider: one.provider.clone(),
            model: one.model.clone(),
            variant: one.variant.clone(),
            service_tier: one.service_tier.clone(),
        })
    }

    pub(super) fn read_local_details_over(&mut self) {
        let local: Vec<_> = ShownBy::peek(&self.details)
            .asked_agents()
            .filter(|agent| self.away(agent).is_none())
            .cloned()
            .collect();
        for agent in local {
            ShownBy::quiet(&mut self.details).forget(&agent);
        }
    }

    pub(super) fn finish_details(
        &mut self,
        agent: String,
        id: details::ReadId,
        result: Result<details::Read, (String, bool)>,
    ) -> Option<Duration> {
        if !self.details.current_read(&agent, id) {
            return None;
        }
        self.apply_agent_details(agent, result)
    }
}

impl Live {
    /// Reads the board and first page of details for the Alfonsos in sight,
    /// and the details alone of those a page only names (`named`).
    pub fn read_agents(&self, data: &mut Data, shown: &HashSet<String>, named: &HashSet<String>) {
        if self.here_conn().is_none() {
            return;
        }
        let now = Instant::now();
        for agent in shown {
            data.check_model_after_move(agent);
        }
        let mut reads = due(data, shown, now);
        reads.extend(named_due(data, shown, named, now));
        for read in reads {
            match read {
                Read::Board { agent, change } => self.read_board(data, agent, change),
                Read::Details { agent, change } => self.read_details(data, agent, change),
            }
        }
    }

    fn read_board(&self, data: &mut Data, agent: String, change: i64) {
        let Some(reached) = self.reach(data, &agent) else {
            return;
        };
        let Some(params) = ShownBy::quiet(&mut data.boards).ask(&agent, change) else {
            return;
        };
        let out = self.out.clone();
        let (asked, guard) = (agent.clone(), reached.clone());
        let task = self
            .runtime
            .spawn(async move { board::read(&guard.conn, &asked, params).await });
        let read = task.abort_handle();
        let guard = reached.clone();
        self.spawn_reached(data, &reached, async move {
            let result = task
                .await
                .unwrap_or_else(|error| Err(format!("The read stopped: {error}")));
            let (retry, wait) = oneshot::channel();
            let (key, first) = (agent.clone(), guard.clone());
            out.change(move |data| {
                if first.current(data) {
                    let _ = retry.send(data.apply_board(key, result));
                }
            });
            if let Ok(Some(pause)) = wait.await {
                tokio::time::sleep(pause).await;
                out.change(move |data| {
                    // A newer fleet change may have started another read
                    // while this retry waited; leave that request recorded.
                    if guard.current(data) && !data.boards.wants(&agent, change) {
                        ShownBy::quiet(&mut data.boards).forget(&agent);
                    }
                });
            }
        });
        self.close_with(data, &reached, read);
    }

    pub(super) fn read_details(&self, data: &mut Data, agent: String, change: i64) {
        let Some(reached) = self.reach(data, &agent) else {
            return;
        };
        let Some(home) = data.chat_of(&agent) else {
            return;
        };
        if reached.conn.paired_fingerprint().is_none() && data.sign_ins_transport_epoch == Some(0) {
            return;
        }
        let work = work_change(data.residences.rows.get(&agent));
        let details = ShownBy::quiet(&mut data.details);
        let Some((id, params)) = details.ask(&agent, change) else {
            return;
        };
        details.read_at(&agent, work, Instant::now());
        // Activity that comes until then is read by the poll this wakes.
        self.wake_in(details::ACTIVITY_EVERY);
        let out = self.out.clone();
        let guard = reached.clone();
        let task = self
            .runtime
            .spawn(async move { details::read(&guard.conn, params).await });
        let read = task.abort_handle();
        let guard = reached.clone();
        self.spawn_reached(data, &reached, async move {
            let result = task
                .await
                .unwrap_or_else(|error| Err((format!("The read stopped: {error}"), false)));
            let (retry, wait) = oneshot::channel();
            let (key, first) = (agent.clone(), guard.clone());
            out.change(move |data| {
                let current = data.details.current_read(&key, id);
                let dropped = if data.chat_of(&key).as_ref() != Some(&home) {
                    Some("the chat changed")
                } else if !first.current(data) {
                    Some("the connection changed")
                } else if !current {
                    Some("the read was replaced")
                } else {
                    None
                };
                if let Some(reason) = dropped {
                    alfonso_core::log_line!("details: {key}: dropped answer because {reason}");
                    if current {
                        ShownBy::quiet(&mut data.details).forget(&key);
                    }
                } else {
                    if let Ok((read, _)) = &result {
                        note_parking_revisions(
                            data,
                            first.conn.paired_fingerprint(),
                            &read.closed_asks,
                        );
                        alfonso_core::log_line!("details: {key}: took answer");
                    }
                    let _ = retry.send(data.finish_details(key, id, result));
                }
            });
            if let Ok(Some(pause)) = wait.await {
                tokio::time::sleep(pause).await;
                out.change(move |data| {
                    if guard.current(data) && data.details.current_read(&agent, id) {
                        ShownBy::quiet(&mut data.details).forget(&agent);
                    }
                });
            }
        });
        self.close_with(data, &reached, read);
    }

    /// A model write that did not answer is checked on its original route,
    /// by reading the saved selection rather than sending the write again.
    pub(super) fn read_details_again(&self, data: &mut Data, agent: &str) {
        let change = details_change(data.residences.rows.get(agent));
        ShownBy::quiet(&mut data.details).forget(agent);
        self.read_details(data, agent.to_owned(), change);
    }
}

fn note_parking_revisions(
    data: &mut Data,
    computer: Option<&str>,
    rows: &[alfonso_core::model::ClosedAsk],
) {
    if rows
        .iter()
        .any(|row| row.reopenable.is_some() || row.reopen_blocked.is_some())
    {
        crate::shown::Shown::apply(&mut data.asks, |asks| asks.note_parking_revisions(computer));
    }
}

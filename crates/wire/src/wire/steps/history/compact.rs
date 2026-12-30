//! One scrolling frontier for the independently paged histories of a chat.

use std::{collections::BTreeMap, sync::Arc};

use serde_json::json;

use super::{Bar, BarPage, BarsRequest, Conn, Edge, Op, PAGE, Refusal, Session, call_options};
use crate::wire::steps::current::Hosts;

type Place = (u64, i64);

#[derive(Default)]
struct Harness {
    oldest: Option<Place>,
    finished: bool,
    bars: Vec<StoredBar>,
}

struct StoredBar {
    cursor: i64,
    bar: Bar,
    newest: bool,
}

pub struct Compact {
    pub(super) session: Session,
    routes: BTreeMap<String, Harness>,
    newest: Arc<Vec<Bar>>,
    older: Arc<Vec<Bar>>,
    listed: bool,
    pending: Option<(u64, bool)>,
    failed: bool,
}

impl Compact {
    pub(super) fn new(session: Session) -> Self {
        Self {
            session,
            routes: BTreeMap::new(),
            newest: Arc::default(),
            older: Arc::default(),
            listed: false,
            pending: None,
            failed: false,
        }
    }

    /// The newest page from each harness. These bars and the live bars
    /// determine the room given to the chart's figures.
    pub fn newest(&self) -> &Arc<Vec<Bar>> {
        &self.newest
    }

    pub fn older(&self) -> &Arc<Vec<Bar>> {
        &self.older
    }

    pub fn is_empty(&self) -> bool {
        self.newest.is_empty() && self.older.is_empty()
    }

    pub fn edge(&self) -> Edge {
        if self.pending.is_some_and(|(_, page)| page) {
            Edge::Reading
        } else if self.failed {
            Edge::Failed
        } else if self.listed && self.routes.values().all(|route| route.finished) {
            Edge::First
        } else {
            Edge::More
        }
    }

    pub(super) fn next(&self, at_edge: bool) -> Option<Kind> {
        if self.pending.is_some() || self.edge() != Edge::More {
            return None;
        }
        if !self.listed {
            return Some(Kind::Hosts);
        }
        if !at_edge {
            return None;
        }
        let (harness, route) = self
            .routes
            .iter()
            .filter(|(_, route)| !route.finished)
            // Read each harness's newest page before trying to go back in any one.
            .max_by_key(|(_, route)| (route.oldest.is_none(), route.oldest))?;
        Some(Kind::Page {
            harness: harness.clone(),
            before: route.oldest.map(|(_, cursor)| cursor),
        })
    }

    pub(super) fn begin(&mut self, serial: u64, kind: &Kind) {
        self.pending = Some((serial, matches!(kind, Kind::Page { .. })));
    }

    pub(super) fn retry(&mut self) -> bool {
        std::mem::take(&mut self.failed)
    }

    pub(super) fn waits(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn reopen(&mut self) -> bool {
        std::mem::take(&mut self.listed) | self.pending.take().is_some() | self.retry()
    }

    pub(super) fn finish(&mut self, read: CompactRead, answer: CompactAnswer) -> bool {
        if !self
            .pending
            .is_some_and(|(serial, _)| serial == read.serial)
            || self.session != read.session
        {
            return false;
        }
        self.pending = None;
        self.failed = match (read.kind, answer) {
            (Kind::Hosts, CompactAnswer::Hosts(result)) => match result {
                Ok(hosts) => {
                    for harness in hosts
                        .live
                        .into_iter()
                        .chain(hosts.history)
                        .chain([self.session.harness.clone()])
                    {
                        self.routes.entry(harness).or_default();
                    }
                    self.listed = true;
                    false
                }
                Err(why) => {
                    crate::log_line!("cache bars: could not read step hosts: {why}");
                    true
                }
            },
            (Kind::Page { harness, before }, CompactAnswer::Page(result)) => match result {
                Ok(page) => !self.join(&harness, before.is_none(), page),
                Err(why) => {
                    crate::log_line!("cache bars: older steps: {}", why.into_words());
                    true
                }
            },
            _ => true,
        };
        true
    }

    fn join(&mut self, harness: &str, newest: bool, page: BarPage) -> bool {
        let Some(route) = self.routes.get_mut(harness) else {
            return false;
        };
        let mut rows = page.steps;
        rows.retain(|(cursor, bar)| {
            route
                .oldest
                .is_none_or(|oldest| (bar.at_ms, *cursor) < oldest)
        });
        let oldest = rows.iter().map(|(cursor, bar)| (bar.at_ms, *cursor)).min();
        if page.earlier_steps && oldest.is_none() {
            return false;
        }
        route.oldest = oldest.or(route.oldest);
        route.finished = !page.earlier_steps;
        route
            .bars
            .extend(rows.into_iter().filter_map(|(cursor, bar)| {
                bar.reported_usage().then_some(StoredBar {
                    cursor,
                    bar,
                    newest,
                })
            }));
        self.publish();
        true
    }

    fn publish(&mut self) {
        if self
            .routes
            .values()
            .any(|route| !route.finished && route.oldest.is_none())
        {
            return;
        }
        // A harness that still has an unread page can have bars older than
        // its frontier. Do not expose another harness's bars past that point.
        let frontier = self
            .routes
            .values()
            .filter(|route| !route.finished)
            .filter_map(|route| route.oldest.map(|(at, _)| at))
            .max();
        let mut rows: Vec<_> = self
            .routes
            .values()
            .flat_map(|route| &route.bars)
            .filter(|row| frontier.is_none_or(|frontier| row.bar.at_ms >= frontier))
            .collect();
        rows.sort_by(|a, b| {
            (a.bar.at_ms, a.bar.harness(), a.cursor).cmp(&(b.bar.at_ms, b.bar.harness(), b.cursor))
        });
        let (mut newest, mut older) = (Vec::new(), Vec::new());
        for row in rows {
            let bars = if row.newest { &mut newest } else { &mut older };
            bars.push(row.bar.clone());
        }
        if *self.newest != newest {
            self.newest = Arc::new(newest);
        }
        if *self.older != older {
            self.older = Arc::new(older);
        }
    }
}

pub(super) enum Kind {
    Hosts,
    Page {
        harness: String,
        before: Option<i64>,
    },
}

pub struct CompactRead {
    pub agent: String,
    pub(super) session: Session,
    pub(super) kind: Kind,
    pub(super) serial: u64,
}

pub enum CompactAnswer {
    Hosts(Result<Hosts, String>),
    Page(Result<BarPage, Refusal>),
}

impl CompactAnswer {
    pub fn version_refused(&self) -> bool {
        matches!(self, Self::Page(Err(Refusal::Malformed(_))))
    }
}

impl CompactRead {
    pub async fn fetch(&self, conn: &Conn) -> CompactAnswer {
        match &self.kind {
            Kind::Hosts => CompactAnswer::Hosts(
                conn.call(
                    Op::UsageStepsHosts,
                    &json!({"session":self.session.session}),
                    call_options(),
                )
                .await
                .map_err(|error| error.to_string())
                .and_then(|bytes| Hosts::read(&bytes)),
            ),
            Kind::Page { harness, before } => {
                let session = Session {
                    harness: harness.clone(),
                    session: self.session.session.clone(),
                };
                CompactAnswer::Page(BarsRequest::new(&session, PAGE, *before).fetch(conn).await)
            }
        }
    }
}

#[cfg(test)]
mod tests;

//! Keeps the Work list the pane showed until its new filter has a first page.

use super::{Filter, Selection, Work};
use crate::source::agent_reads::Page;
use crate::state::{App, Which};
use crate::views::{Component, NodeView};
use rune::{LiveRegion, Tx, WakeKey};
use serde_json::Value;
use std::rc::Rc;

const FADE_AFTER: f64 = 0.12;
const NAME_AFTER: f64 = 1.;
const WAKE: WakeKey = WakeKey::new(0x574f_524b_4649_4c54);

pub(super) struct Reading {
    agent: String,
    pub(super) previous: Selection,
    pub(super) items: Rc<[Work]>,
    since: f64,
    pub(super) faded: bool,
    pub(super) named: bool,
}

impl Reading {
    pub(super) fn for_agent(&self, agent: &str) -> bool {
        self.agent == agent
    }
}

fn needs_first(s: &App, agent: &str, choice: Filter, items: &[Work]) -> bool {
    !items.iter().any(|item| choice.admits(item)) && awaiting_first(s, agent, choice)
}

fn awaiting_first(s: &App, agent: &str, choice: Filter) -> bool {
    let Some(kind) = choice.wire() else {
        return false;
    };
    if s.sample() {
        return false;
    }
    let older = s.data.older_work(agent, Some(kind));
    if older.is_some_and(|older| older.first_page_answered() || older.failed.is_some()) {
        return false;
    }
    older.is_some_and(|older| older.reading)
        || s.data
            .detail_page(&Page::Work(agent.into(), Some(kind)))
            .is_some()
}

pub(super) fn choose(s: &mut App, pane: u64, agent: &str, choice: Filter, tx: &mut Tx) {
    let window = tx.window_key();
    let own = &s.windows.get(window).panes.work;
    let selected = own.selection(pane);
    if selected.filter == choice {
        return;
    }
    let previous = own.reading_in(pane, agent);
    let snapshot = match s.agent_model(agent).work() {
        Some(items) if needs_first(s, agent, choice, items) => {
            if let Some(wait) = previous.filter(|wait| wait.previous.filter != choice) {
                Some(Reading {
                    agent: wait.agent.clone(),
                    previous: wait.previous,
                    items: wait.items.clone(),
                    since: tx.clock(),
                    faded: wait.faded,
                    named: false,
                })
            } else if previous.is_none() && !needs_first(s, agent, selected.filter, items) {
                Some(Reading {
                    agent: agent.into(),
                    previous: selected,
                    items: Rc::from(items),
                    since: tx.clock(),
                    faded: false,
                    named: false,
                })
            } else {
                None
            }
        }
        _ => None,
    };
    let returning = previous
        .filter(|wait| wait.previous.filter == choice)
        .map(|wait| wait.previous);
    let own = &mut s.windows.get_mut(window).panes.work;
    if let Some(old) = returning {
        own.selections.insert(pane, old);
    } else {
        own.select(pane, choice);
    }
    if let Some(wait) = snapshot {
        own.waiting.insert(pane, wait);
    } else {
        own.waiting.remove(&pane);
    }
    s.wake_for_poll();
}

/// A new filter needs its first page even though the scroll position still
/// belongs to the old list and cannot request pages for the new one.
pub(crate) fn reads(s: &App, which: impl Which) -> Vec<(Page, Value)> {
    let own = &s.windows.get(which).panes.work;
    let root = &s.view_of(which).root;
    root.panes()
        .into_iter()
        .filter_map(|(pane, component)| {
            if component != Component::Work {
                return None;
            }
            let (_, agent) = root.pane_subject(pane)?;
            s.agent(agent)?;
            own.reading_in(pane, agent)?;
            if !awaiting_first(s, agent, own.selection(pane).filter) {
                return None;
            }
            let page = Page::Work(agent.into(), own.page_kind(pane));
            let params = s.data.detail_page(&page)?;
            Some((page, params))
        })
        .collect()
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return false;
    };
    let root = &s.view_of(window).root;
    let in_sight: Vec<(u64, String)> = root
        .panes()
        .into_iter()
        .filter_map(|(pane, component)| {
            if component != Component::Work {
                return None;
            }
            let (_, agent) = root.pane_subject(pane)?;
            s.windows.get(window).panes.work.reading_in(pane, agent)?;
            Some((pane, agent.to_owned()))
        })
        .collect();
    let now = tx.clock();
    let mut due = f64::INFINITY;
    let mut changed = false;
    for (pane, agent) in in_sight {
        let own = &s.windows.get(window).panes.work;
        let selected = own.selection(pane);
        let wait = &own.waiting[&pane];
        let settled = !awaiting_first(s, &agent, selected.filter);
        if settled {
            let failed = s
                .data
                .older_work(&agent, selected.filter.wire())
                .is_some_and(|older| older.failed.is_some());
            if wait.named
                && !failed
                && let Filter::Only(kind) = selected.filter
            {
                tx.announce(format!("Showing {}", kind.plural()), LiveRegion::Polite);
            }
            s.windows.get_mut(window).panes.work.waiting.remove(&pane);
            changed = true;
            continue;
        }
        let fade_at = wait.since + FADE_AFTER;
        let name_at = wait.since + NAME_AFTER;
        if !wait.faded && now < fade_at {
            due = due.min(fade_at);
        } else if !wait.named && now < name_at {
            due = due.min(name_at);
        }
        let faded = wait.faded || now >= fade_at;
        let named = now >= name_at;
        if faded != wait.faded || named != wait.named {
            let own = &mut s.windows.get_mut(window).panes.work;
            if let Some(wait) = own.waiting.get_mut(&pane) {
                if named && !wait.named {
                    tx.announce("Reading…", LiveRegion::Polite);
                }
                wait.faded = faded;
                wait.named = named;
            }
            changed = true;
        }
    }
    if due.is_finite() {
        tx.wake_at_key(WAKE, due);
    } else {
        tx.cancel_wake(WAKE);
    }
    changed
}

//! The Magic Context reads requested by visible cache panes.

use std::collections::HashMap;
use std::rc::Rc;

use alfonso_core::model::ViewRef;
use alfonso_core::panes::cache;
use alfonso_core::wire::cache_why::{self, Version};
use alfonso_core::wire::context::SessionRef;

use super::{Data, Live};
use crate::state::App;
use crate::views::{Component, NodeView as _};

pub(crate) struct Demand {
    pub key: String,
    pub measured: Rc<cache::ReadDemand>,
    pub details: bool,
    pub full: bool,
}

impl Data {
    pub(crate) fn cache_reasons(&self, views: &[ViewRef]) -> HashMap<ViewRef, String> {
        views
            .iter()
            .filter_map(|view| {
                let subject = self
                    .runners
                    .context_ref((view.harness.clone(), view.session.clone()))?;
                match self.cache_why.of(&subject, view.version)? {
                    Version::Known(decision) => Some((view.clone(), cache_why::words(decision))),
                    _ => None,
                }
            })
            .collect()
    }
}

/// Reads the cache reasons the Cache panes of every open window measured. A
/// measured pane's reasons are read only while a window still shows it on
/// the Alfonso it was measured for, and not while a quick session covers it
/// there: what it measured then waits for Back.
pub(crate) fn poll(s: &mut App) {
    let mut active = Vec::new();
    for window in s.windows.ids() {
        if s.covered(window) {
            continue;
        }
        let root = &s.view_of(window).root;
        // Each window records what its own Cache panes measured.
        for (pane, demand) in s.windows.get(window).panes.cache.demands.borrow().iter() {
            let key = match root.pane_tabs(*pane).map(|(component, _)| component) {
                Some(Component::Cache) if !s.sample() => {
                    root.pane_subject(*pane).map(|(_, agent)| agent)
                }
                _ => None,
            };
            // The poll runs before the draw: a tab or the group's Alfonso can
            // already have changed even if the last frame still measured the
            // old one.
            if key == Some(&demand.key) {
                active.push(demand.measured.clone());
            }
        }
    }
    s.cache_reads.follow(active);
    for (key, batch) in &mut s.cache_reads.batches {
        if let Some(subject) = s.data.runners.context_ref(key.clone()) {
            let versions = batch.due(&s.data.cache_why, &subject);
            if !versions.is_empty() && read_reasons(s.live.as_ref(), &mut s.data, subject, versions)
            {
                batch.dispatched();
            }
        }
    }
}

fn read_reasons(
    live: Option<&Live>,
    data: &mut Data,
    subject: SessionRef,
    versions: &[u64],
) -> bool {
    #[cfg(test)]
    if let Some(calls) = &mut data.cache_why_calls {
        data.cache_why.begin(&subject, versions);
        calls.push((subject, versions.to_vec()));
        return true;
    }
    let Some(live) = live else { return false };
    let key = (subject.harness.clone(), subject.session.clone());
    let Some(reached) = live.reach_chat(data, &key) else {
        return false;
    };
    data.cache_why.begin(&subject, versions);
    let request = cache_why::read(&subject, versions);
    let versions = versions.to_vec();
    let moves = data.context_moves.on(&reached.conn);
    let (out, guard) = (live.out.clone(), reached.clone());
    live.spawn_reached(data, &reached, async move {
        let result = request.fetch(&guard.conn, &moves).await;
        out.change(move |data| {
            if guard.current(data) {
                data.cache_why.landed(&subject, &versions, result);
            }
        });
    });
    true
}

//! Asks Service Connections whether the Fonsos of the projects in sight
//! hear about their GitHub repositories: when a project's page comes into
//! sight and once GitHub is connected or disconnected. Where Service
//! Connections doesn't know right now, it is asked again a minute later
//! while the page is still there. Any other failure is left until the page
//! is opened again.

use std::collections::{BTreeMap, BTreeSet};

use alfonso_core::wire::connections::coverage::{self, Coverage};
use alfonso_core::wire::{call, call_options};

use super::*;

/// How long until a repository nobody knew about is asked about again, in
/// seconds.
const AGAIN: f64 = 60.;

#[derive(Default)]
pub(super) struct Asking {
    /// The repository of the project's page each window shows, by the
    /// window's number.
    seen: BTreeMap<u64, String>,
    due: BTreeSet<String>,
    /// When to ask again about those nobody knew about.
    again: BTreeMap<String, f64>,
    /// The question under way.
    out: Option<u64>,
}

impl Asking {
    #[cfg(all(test, tests_in = "source"))]
    pub(super) fn under_way(&self) -> Option<u64> {
        self.out
    }

    /// The connection changed, which can change every answer.
    pub(super) fn all_due(&mut self) {
        self.due = self.seen.values().cloned().collect();
        // An answer under way is older than the change.
        self.out = None;
    }
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) {
    look(s);
    let now = crate::shared_clock::now(s, tx).seconds();
    let asking = &mut quiet(s).asking;
    let again: Vec<String> = asking
        .again
        .iter()
        .filter(|(_, at)| **at <= now)
        .map(|(name, _)| name.clone())
        .collect();
    for name in again {
        asking.again.remove(&name);
        asking.due.insert(name);
    }
    if let Some(next) = asking.again.values().copied().reduce(f64::min) {
        tx.wake_after(Duration::from_secs_f64(next - now));
    }
    ask(s);
}

/// Notes the repositories in sight. One that is new there is due; one that
/// left isn't asked about any more.
fn look(s: &mut App) {
    let now: BTreeMap<u64, String> = if may_start(s) {
        s.windows
            .ids()
            .into_iter()
            .filter_map(|window| {
                let repository = crate::panes::projects::shown_repository(s, window)?;
                Some((s.windows.number(window), repository))
            })
            .collect()
    } else {
        BTreeMap::new()
    };
    let asking = &mut quiet(s).asking;
    if asking.seen == now {
        return;
    }
    for (window, name) in &now {
        if asking.seen.get(window) != Some(name) {
            asking.due.insert(name.clone());
        }
    }
    asking.seen = now;
    let Asking {
        seen, due, again, ..
    } = asking;
    let in_sight = |name: &String| seen.values().any(|held| held == name);
    due.retain(in_sight);
    again.retain(|name, _| in_sight(name));
}

fn ask(s: &mut App) {
    let asking = &driver(s).asking;
    if asking.due.is_empty() || asking.out.is_some() {
        return;
    }
    let names: Vec<String> = asking.due.iter().take(coverage::MOST).cloned().collect();
    #[cfg(all(test, tests_in = "source"))]
    if driver(s).script.is_some() {
        let driver = quiet(s);
        let number = driver.next_number();
        driver.asking.due.clear();
        driver.asking.out = Some(number);
        driver.script.as_mut().unwrap().asked.push(names);
        return;
    }
    // Without a link the names stay due, and its first frame asks.
    let Some(consumer) = s
        .live
        .as_ref()
        .and_then(|live| live.consumer.get().cloned())
    else {
        return;
    };
    let Some((runtime, out)) = link(s) else {
        return;
    };
    let driver = quiet(s);
    let number = driver.next_number();
    for name in &names {
        driver.asking.due.remove(name);
    }
    driver.asking.out = Some(number);
    let (target, identity, body) = coverage::request(&names);
    runtime.spawn(async move {
        let reply = call(&consumer, target, identity, body, call_options()).await;
        let rows = coverage::reply(reply);
        if rows.is_none() {
            alfonso_core::log_line!("GitHub coverage: no answer this app can read");
        }
        out.send(Arrived::Coverage(number, rows));
    });
}

/// Takes the answer numbered `number`. Returns whether a page shows
/// something else now.
pub(super) fn take(
    s: &mut App,
    number: u64,
    rows: Option<Vec<(String, Coverage)>>,
    now: f64,
) -> bool {
    let asking = &mut quiet(s).asking;
    if asking.out != Some(number) {
        return false;
    }
    asking.out = None;
    let mut changed = false;
    for (name, coverage) in rows.into_iter().flatten() {
        if coverage == Coverage::Unknown {
            // What stood there stays: nobody said it is otherwise.
            let asking = &mut quiet(s).asking;
            if asking.seen.values().any(|held| *held == name) {
                asking.again.insert(name, now + AGAIN);
            }
        } else if Shown::peek(&s.data.github_connection).coverage.get(&name) != Some(&coverage) {
            s.data.github_connection.coverage.insert(name, coverage);
            changed = true;
        }
    }
    changed
}

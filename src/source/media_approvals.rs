//! Follows waiting jobs only on computers whose approval lists give an
//! Fonso in sight a reason to follow them. The filing computer need not
//! be the computer that now holds that Fonso.

mod links;
pub(crate) use links::Link;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use alfonso_core::wire::{
    Op, REOPEN_AFTER, awaited,
    conn::Conn,
    consent::{Approvals, Spending},
};
use subc_client_rs::{CallError, SubscribeOptions};
use tokio::task::AbortHandle;

use super::{Data, Live, Out, computer_lists::paired_conn};
use crate::shown::Shown;

/// None for this computer, otherwise the fingerprint of the list and watch.
type Computer = Option<String>;

#[derive(Default)]
pub(super) struct Held {
    index: CardIndex,
    serial: u64,
    tasks: BTreeMap<Computer, Task>,
    inbox: Vec<Arrival>,
    snapshots: BTreeMap<Computer, Snapshot>,
}

#[derive(Default)]
struct CardIndex {
    version: Option<u64>,
    // Per Fonso and filing computer, the last expiry of any pending media
    // card, in this computer's time; None if a card has no expiry. Only
    // approval changes, which a computer's clock counts among, rebuild it.
    agents: HashMap<String, BTreeMap<Computer, Option<i64>>>,
}

impl CardIndex {
    fn refresh(&mut self, approvals: &Shown<Approvals>) {
        let version = Shown::version(approvals);
        if self.version == Some(version) {
            return;
        }
        self.version = Some(version);
        let approvals = Shown::peek(approvals);
        self.agents.clear();
        for card in approvals.cards.values() {
            let Some(scope) = &card.spend_scope else {
                continue;
            };
            let Some(agent) = scope.agent_id.as_ref().filter(|id| !id.is_empty()) else {
                continue;
            };
            if card.state != "pending" || !matches!(scope.kind, Spending::Media(_)) {
                continue;
            }
            let computer = approvals.computer_of(&card.id);
            let listed = match computer {
                None => approvals.read && approvals.failed.is_none(),
                Some(at) => approvals
                    .listed_on(at)
                    .is_some_and(|list| list.read && list.failed.is_none()),
            };
            if listed {
                let clock = approvals.clock_on(computer);
                let end = card.expires_at.map(|at| clock.our_time(at));
                self.agents
                    .entry(agent.clone())
                    .or_default()
                    .entry(computer.map(str::to_owned))
                    .and_modify(|last| *last = last.zip(end).map(|(a, b)| a.max(b)))
                    .or_insert(end);
            }
        }
    }

    fn wanted(&self, agents: &HashSet<String>, now: i64) -> BTreeSet<Computer> {
        agents
            .iter()
            .filter_map(|agent| self.agents.get(agent))
            .flatten()
            .filter(|(_, expiry)| expiry.is_none_or(|end| end > now))
            .map(|(computer, _)| computer.clone())
            .collect()
    }
}

struct Task {
    serial: u64,
    abort: AbortHandle,
}

impl Drop for Task {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

/// Identity belongs to one opening, not to the computer or its job list.
/// A retained identity cannot compare equal to a later opening's identity.
#[derive(Clone, Debug)]
struct Opening(Arc<AtomicBool>);

impl Opening {
    fn is_live(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    fn end(&self) {
        self.0.store(false, Ordering::Release);
    }
}

impl PartialEq for Opening {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Opening {}

struct EndOpening(Opening);

impl Drop for EndOpening {
    fn drop(&mut self) {
        self.0.end();
    }
}

#[derive(PartialEq, Eq)]
struct Snapshot {
    opening: Opening,
    jobs: Arc<awaited::Jobs>,
}

struct Arrival {
    computer: Computer,
    serial: u64,
    snapshot: Option<Snapshot>,
}

impl Held {
    fn stop(&mut self, computer: &Computer) -> bool {
        self.tasks.remove(computer);
        if let Some(snapshot) = self.snapshots.remove(computer) {
            snapshot.opening.end();
            return true;
        }
        false
    }

    fn arrive(&mut self, arrival: Arrival) -> bool {
        let Arrival {
            computer,
            serial,
            snapshot,
        } = arrival;
        if self
            .tasks
            .get(&computer)
            .is_none_or(|task| task.serial != serial)
        {
            return false;
        }
        match snapshot {
            Some(snapshot) if snapshot.opening.is_live() => {
                if self.snapshots.get(&computer) == Some(&snapshot) {
                    return false;
                }
                self.snapshots.insert(computer, snapshot);
                true
            }
            Some(_) => false,
            None => self.snapshots.remove(&computer).is_some(),
        }
    }
}

impl Data {
    /// Old jobs are no longer usable as soon as the computer's link changes.
    pub(super) fn stop_media_approvals(&mut self, computer: Option<&str>) {
        Shown::apply(&mut self.media_approvals, |held| {
            held.stop(&computer.map(str::to_owned))
        });
    }
}

pub(crate) fn poll(
    live: Option<&Live>,
    data: &mut Data,
    agents: HashSet<String>,
    now: i64,
) -> bool {
    let before = crate::shown::write_stamp();
    let held = Shown::quiet(&mut data.media_approvals);
    let wanted = if live.is_some() && !agents.is_empty() {
        held.index.refresh(&data.approvals);
        held.index.wanted(&agents, now)
    } else {
        BTreeSet::new()
    };
    let gone: Vec<_> = held
        .tasks
        .keys()
        .filter(|at| !wanted.contains(*at))
        .cloned()
        .collect();
    Shown::apply(&mut data.media_approvals, |held| {
        let mut changed = false;
        for at in gone {
            changed |= held.stop(&at);
        }
        // A window can hide the last chat in the same frame that takes a
        // snapshot. Reconcile visibility before using any queued job rows.
        for arrival in std::mem::take(&mut held.inbox) {
            changed |= held.arrive(arrival);
        }
        changed
    });
    if let Some(live) = live {
        for at in wanted {
            if Shown::peek(&data.media_approvals).tasks.contains_key(&at) {
                continue;
            }
            let conn = match &at {
                None if data.sign_ins_transport_epoch != Some(0) => live.here_conn(),
                None => None,
                Some(at) => data
                    .computer_bindings
                    .get(at)
                    .and_then(|binding| paired_conn(data, binding)),
            };
            if let Some(conn) = conn {
                let held = Shown::quiet(&mut data.media_approvals);
                held.serial = held
                    .serial
                    .checked_add(1)
                    .expect("waiting job watch serial");
                let serial = held.serial;
                let abort = live
                    .runtime
                    .spawn(follow(conn, at.clone(), serial, live.out.clone()))
                    .abort_handle();
                held.tasks.insert(at, Task { serial, abort });
            }
        }
    }
    crate::shown::write_stamp() != before
}

async fn follow(conn: Conn, computer: Computer, serial: u64, out: Out) {
    let send = |snapshot| {
        let arrival = Arrival {
            computer: computer.clone(),
            serial,
            snapshot,
        };
        out.change(move |data| Shown::quiet(&mut data.media_approvals).inbox.push(arrival))
    };
    let mut backoff = REOPEN_AFTER;
    let mut last_failure = None;
    loop {
        let Some((end, heard)) = one_opening(&conn, &send).await else {
            return;
        };
        if heard || end.is_ok() {
            backoff = REOPEN_AFTER;
        }
        let wait = match end {
            Ok(()) => REOPEN_AFTER,
            Err(reason) => {
                if last_failure != Some(reason) {
                    alfonso_core::log_line!("waiting jobs: {reason}");
                }
                let wait = backoff;
                backoff = (backoff * 2).min(Duration::from_secs(60));
                wait
            }
        };
        last_failure = end.err();
        tokio::time::sleep(wait).await;
    }
}

/// None means the window is gone. Otherwise report why the opening ended
/// and whether it delivered a snapshot, for the retry delay.
async fn one_opening(
    conn: &Conn,
    send: &impl Fn(Option<Snapshot>) -> bool,
) -> Option<(Result<(), &'static str>, bool)> {
    let mut watch = match conn
        .watch(
            Op::CoreAwaitedApprovalsWatch,
            &serde_json::json!({}),
            SubscribeOptions::default(),
        )
        .await
    {
        Ok(watch) => watch,
        Err(error) => return Some((Err(watch_error(&error)), false)),
    };
    let opening = EndOpening(Opening(Arc::new(AtomicBool::new(true))));
    let mut stream = awaited::Stream::default();
    let mut last: Option<Arc<awaited::Jobs>> = None;
    let invalid = loop {
        let Some(bytes) = watch.next().await else {
            break false;
        };
        let Ok((jobs, errors)) = stream.frame(&bytes) else {
            break true;
        };
        for error in errors {
            alfonso_core::log_line!("waiting jobs: skipped {error}");
        }
        if last.as_deref() != Some(&jobs) {
            let jobs = Arc::new(jobs);
            if !send(Some(Snapshot {
                opening: opening.0.clone(),
                jobs: jobs.clone(),
            })) {
                return None;
            }
            last = Some(jobs);
        }
    };
    // When the stream stops, frames already in the window's queue belong to
    // a dead opening, even if the close's status has not arrived yet.
    drop(opening);
    let heard = last.is_some();
    if heard && !send(None) {
        return None;
    }
    let end = if invalid {
        Err("discarded invalid snapshot or sequence gap")
    } else {
        watch.ended().await.map_err(|error| watch_error(&error))
    };
    Some((end, heard))
}

fn watch_error(error: &CallError) -> &'static str {
    match error {
        CallError::Module(_) => "watch refused",
        _ => "watch unavailable",
    }
}

#[cfg(all(test, tests_in = "source"))]
mod tests;

//! Follows the moves to another harness of the Alfonsos the window shows:
//! the one whose details dialog is open, and each whose chat is in sight
//! while Prefrontal's fleet row lists an open move for it. Each has its own
//! `agent.switch_status_watch`, which ends when the Alfonso leaves sight.
//! What a notice means is core's ([`alfonso_core::wire::harness_switch`]).

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use alfonso_core::panes::details_dialog::harness::followed;
use alfonso_core::wire::harness_switch::{self as wire, Followed, Notice, Switch};
use alfonso_core::wire::{REOPEN_AFTER, retry_wait};
use tokio::task::JoinHandle;

use crate::shown::Shown;
use crate::source::reach::Reached;
use crate::source::{Data, Live};
use crate::state::App;

/// The moves the window follows, by Alfonso.
#[derive(Default)]
pub(crate) struct Moves {
    pub followed: HashMap<String, Followed>,
    /// The watch of each followed Alfonso, once it could start. Dropping
    /// one ends its watch.
    watches: HashMap<String, Subscription>,
}

struct Subscription {
    task: Option<JoinHandle<()>>,
    identity: Arc<()>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        // Dropping the task drops the stream, even while it waits to reopen.
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl Moves {
    /// The move held for `agent`, open or ended while followed.
    pub(crate) fn record(&self, agent: &str) -> Option<&Switch> {
        self.followed.get(agent)?.record.as_ref()
    }

    /// Whether a watch runs for `agent`.
    #[cfg(test)]
    pub(crate) fn watching(&self, agent: &str) -> bool {
        self.watches.contains_key(agent)
    }

    pub(crate) fn watch_id(&self, agent: &str) -> Option<&Arc<()>> {
        self.watches.get(agent).map(|watch| &watch.identity)
    }

    pub(crate) fn follows(&self, agent: &str) -> bool {
        self.followed.contains_key(agent) || self.watches.contains_key(agent)
    }

    /// Follows the move of `agent`, as its watch does once it is open.
    #[cfg(test)]
    pub(crate) fn follow_for_test(&mut self, agent: &str) {
        self.followed.entry(agent.to_owned()).or_default();
    }

    /// Stops following the move of `agent`; the next poll that wants it
    /// watches it again, through the link it is read through then.
    pub(crate) fn forget(&mut self, agent: &str) {
        self.watches.remove(agent);
        self.followed.remove(agent);
    }

    /// The watch of `agent`'s move was closed with the link it ran over. The
    /// move stays as last told, and the next poll that wants it watches again.
    pub(crate) fn unwatch(&mut self, agent: &str) {
        self.watches.remove(agent);
    }

    /// A move a press here started, so its ending shows even when it ends
    /// before the watch has shown it open.
    pub(crate) fn started(data: &mut Data, agent: &str, switch_id: String) {
        Shown::apply(&mut data.moves, |moves| {
            let Some(held) = moves.followed.get_mut(agent) else {
                return false;
            };
            if held.started.as_ref() == Some(&switch_id) {
                return false;
            }
            held.started = Some(switch_id);
            true
        });
    }
}

/// Takes the move as Prefrontal now gives it, for an Alfonso still followed.
pub(crate) fn apply(data: &mut Data, agent: &str, record: Option<Switch>, at_ms: i64) {
    Shown::apply(&mut data.moves, |moves| {
        moves
            .followed
            .get_mut(agent)
            .is_some_and(|held| held.apply(record, at_ms))
    });
}

/// Starts a watch for each Alfonso that came into sight and ends the watch
/// of each that left. True when what the window holds changed.
pub(crate) fn poll(s: &mut App) -> bool {
    let wanted = wanted(s);
    let moves = Shown::peek(&s.data.moves);
    let left: Vec<String> = moves
        .followed
        .keys()
        .filter(|agent| !wanted.contains(*agent))
        .cloned()
        .collect();
    let came: Vec<String> = wanted
        .iter()
        .filter(|agent| !moves.watches.contains_key(*agent))
        .cloned()
        .collect();
    if left.is_empty() && came.is_empty() {
        return false;
    }
    let mut changed = false;
    if !left.is_empty() {
        Shown::apply(&mut s.data.moves, |moves| {
            for agent in &left {
                moves.watches.remove(agent);
                moves.followed.remove(agent);
            }
            true
        });
        changed = true;
    }
    for agent in came {
        changed |= start(s, agent);
    }
    changed
}

/// Who the window follows now.
/// The moves every open window follows: whichever window's frame polls,
/// the same moves are watched.
fn wanted(s: &App) -> BTreeSet<String> {
    let chats: Vec<String> = s
        .chats_in_sight()
        .into_iter()
        .filter_map(|(subject, _)| match subject {
            crate::chat::subject::Subject::Alfonso(id) => Some(id),
            _ => None,
        })
        .collect();
    let open_move = |agent: &str| {
        s.data
            .residence(agent)
            .and_then(|row| row.switch.as_ref())
            .is_some_and(|summary| summary.open())
    };
    let mut wanted = followed(None, chats.iter().map(String::as_str), open_move);
    for window in s.windows.ids() {
        let details = crate::dialog::details::shown_agent(s, window);
        wanted.extend(followed(details, std::iter::empty(), open_move));
    }
    wanted
}

/// Opens `agent`'s watch. A window drawn for a picture with no link holds
/// the state it was given, and reads nothing.
fn start(s: &mut App, agent: String) -> bool {
    let identity = Arc::new(());
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let reply = calls(
            alfonso_core::wire::Op::CoreAgentSwitchStatusWatch,
            wire::watch_params(&agent),
        );
        let first = reply.ok().and_then(|bytes| wire::notice(&bytes).ok());
        Shown::apply(&mut s.data.moves, |moves| {
            moves.watches.insert(
                agent.clone(),
                Subscription {
                    task: None,
                    identity,
                },
            );
            moves.followed.entry(agent.clone()).or_default();
            true
        });
        if let Some(Notice::Resync(record) | Notice::Changes(record)) = first {
            let at_ms = s.app_clock_ms();
            apply(&mut s.data, &agent, record, at_ms);
        }
        return true;
    }
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let Some(reached) = live.reach(&mut s.data, &agent) else {
        return false;
    };
    let task = follow(live, reached.clone(), agent.clone(), identity.clone());
    live.close_with(&mut s.data, &reached, task.abort_handle());
    Shown::apply(&mut s.data.moves, |moves| {
        moves.watches.insert(
            agent.clone(),
            Subscription {
                task: Some(task),
                identity,
            },
        );
        moves.followed.entry(agent).or_default();
        true
    });
    true
}

/// Closing and reopening Details can replace the watch without changing
/// the computer or its connection. Aborting a task leaves its queued notices.
pub(crate) fn apply_notice(
    data: &mut Data,
    reached: &Reached,
    watch: &Arc<()>,
    record: Option<Switch>,
    at_ms: i64,
) {
    if reached.current(data)
        && let Some(agent) = reached.agent()
        && Shown::peek(&data.moves)
            .watch_id(agent)
            .is_some_and(|active| Arc::ptr_eq(active, watch))
    {
        apply(data, agent, record, at_ms);
    }
}

fn follow(live: &Live, reached: Reached, agent: String, identity: Arc<()>) -> JoinHandle<()> {
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let mut failures = 0u32;
        loop {
            let ended = match wire::watch(&reached.conn, &agent).await {
                Ok(mut watch) => loop {
                    match watch.next().await {
                        Ok(Some(Notice::Resync(record) | Notice::Changes(record))) => {
                            failures = 0;
                            let held = reached.clone();
                            let id = identity.clone();
                            let at_ms = crate::state::now_ms();
                            if !out
                                .change(move |data| apply_notice(data, &held, &id, record, at_ms))
                            {
                                return;
                            }
                        }
                        Ok(Some(Notice::Other(kind))) => {
                            alfonso_core::log_line!("harness move: passed over a {kind} notice");
                        }
                        Ok(None) => break Ok(()),
                        Err(error) => break Err(error),
                    }
                },
                Err(error) => Err(error),
            };
            // A clean end reopens after a pause, so a watch that ends at
            // once can't spin; a failure waits longer each time.
            let delay = match ended {
                Ok(()) => {
                    failures = 0;
                    REOPEN_AFTER
                }
                Err(error) => {
                    if failures == 0 {
                        alfonso_core::log_line!("harness move: the status watch ended: {error}");
                    }
                    failures = failures.saturating_add(1);
                    retry_wait(failures)
                }
            };
            tokio::time::sleep(delay).await;
        }
    })
}

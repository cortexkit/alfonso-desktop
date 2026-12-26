//! Reads for the side in sight beside a delegated transcript.

use std::time::{Duration, Instant};

use alfonso_core::panes::work_side::{ChatStands, Worker, read_plan};
use alfonso_core::wire::session_facts;

use super::{Data, Live};

#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Read {
    Facts(alfonso_core::wire::transcript::Key),
    Breakdown(alfonso_core::wire::context::SessionRef),
}

/// Takes the reads due for a visible side, and returns any facts read that is not yet due.
pub(crate) fn poll(
    live: Option<&Live>,
    data: &mut Data,
    worker: &Worker,
    now: Instant,
) -> Option<Duration> {
    let live = live.filter(|live| live.here_conn().is_some());
    #[cfg(test)]
    let recorded = data.work_calls.is_some();
    #[cfg(not(test))]
    let recorded = false;
    if live.is_none() && !recorded {
        return None;
    }
    // A worker's chat is read from the computer its Alfonso is read from,
    // and from nowhere while that computer's link has not answered.
    let connected = match live {
        Some(live) => Some((live, live.reach_chat(data, &worker.key)?)),
        None => None,
    };
    let chat = ChatStands {
        revision: data.chat_list_revision(&worker.key),
        in_turn: data.chat_in_turn(&worker.key),
        refused: data.chat_refused(&worker.key),
    };
    let plan = read_plan(worker, chat, &data.work_facts, &data.work_breakdowns, now);
    if plan.facts_due() {
        data.work_facts.begin(&worker.key, plan.revision, now);
        #[cfg(test)]
        if let Some(calls) = &mut data.work_calls {
            calls.push(Read::Facts(worker.key.clone()));
        }
        if let Some((live, reached)) = &connected {
            let (key, guard, out) = (worker.key.clone(), reached.clone(), live.out.clone());
            live.spawn_reached(data, reached, async move {
                let result = session_facts::read(&guard.conn, &key).await;
                out.change(move |data| {
                    if guard.current(data) {
                        data.apply_chat_read(&key, result, |data, result| {
                            data.work_facts.apply(&key, result);
                        });
                    }
                });
            });
        }
    }
    if let Some(session) = plan.breakdown {
        if plan.refresh_breakdown {
            data.work_breakdowns.read_again(&session);
        }
        #[cfg(test)]
        if let Some(calls) = &mut data.work_calls {
            calls.push(Read::Breakdown(session.clone()));
            data.work_breakdowns.set_asked(&session);
        }
        if let Some((live, reached)) = &connected {
            live.work_breakdown(data, reached, session);
        }
    }
    plan.facts_in.filter(|delay| !delay.is_zero())
}

//! One state read per visible worker, shared by all windows. A change outlives
//! the window that asked for it. It is never repeated to find out what happened.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use alfonso_core::log_line;
use alfonso_core::panes::details_dialog::{remote_actions::Offer, shown_source::ShownSource};
use alfonso_core::wire::worker_control::{
    self as wire, Action, ControlParams, ControlStateParams, ReadError, Refusal, State, Status,
};
use alfonso_core::wire::{
    Op, ask_again::AskAgain, bindings::Binding, call_options, conn::DetailsCatalog,
};
use rune::Tx;

use super::{Data, Live, reader_reads::reader_time};
use crate::{shown::Shown, state::App};

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) struct Attempt {
    pub agent: String,
    pub worker: String,
    binding: u64,
    computer: Option<String>,
    receipt: u64,
    pub writable: bool,
}

impl Attempt {
    pub fn current(data: &Data, agent: &str, worker: &str) -> Option<Self> {
        let binding = data.binding_number(agent)?;
        let (computer, receipt, writable) = match data.shown_source(agent) {
            ShownSource::Local => {
                if !data.link.is_connected() || !data.module_names.worker_control() {
                    return None;
                }
                (None, Shown::version(&data.module_names), true)
            }
            ShownSource::Paired(holder) => {
                let id = holder.fingerprint;
                let link = data.computer_bindings.get(&id)?;
                let offers = &data.details_actions.offers;
                let receipt = offers.receipt(&id, link)?;
                let catalog = offers.catalog(&id, link)?;
                if catalog.offer(link, Op::CoreWorkerControlState) != Offer::Shared {
                    return None;
                }
                (
                    Some(id),
                    receipt,
                    catalog.offer(link, Op::CoreWorkerControl) == Offer::Shared,
                )
            }
            ShownSource::Unavailable(_) => return None,
        };
        Some(Self {
            agent: agent.into(),
            worker: worker.into(),
            binding,
            computer,
            receipt,
            writable,
        })
    }

    fn peer(&self, data: &Data) -> Option<(Binding, DetailsCatalog)> {
        let id = self.computer.as_deref()?;
        let link = data.computer_bindings.get(id)?;
        let offers = &data.details_actions.offers;
        (offers.receipt(id, link)? == self.receipt)
            .then_some((link.clone(), offers.catalog(id, link)?.clone()))
    }

    pub fn valid(&self, data: &Data) -> bool {
        Self::current(data, &self.agent, &self.worker).as_ref() == Some(self)
    }
}

#[derive(Default)]
pub(crate) struct Controls {
    rows: HashMap<Attempt, Row>,
    serial: u64,
}

#[derive(Default)]
pub(crate) struct Row {
    pub status: Option<Status>,
    pub words: Option<&'static str>,
    pub revision: u64,
    busy: Option<u64>,
    changing: bool,
    due: Option<Instant>,
    retry: AskAgain<(), Instant>,
}

impl Controls {
    pub fn row(&self, at: &Attempt) -> Option<&Row> {
        self.rows.get(at)
    }

    fn start(&mut self, at: &Attempt, action: Option<Action>) -> u64 {
        self.serial += 1;
        let row = self.rows.entry(at.clone()).or_default();
        row.busy = Some(self.serial);
        row.due = None;
        if let Some(action) = action {
            row.changing = true;
            row.status = None;
            row.words = Some(match action {
                Action::Pause => "Pausing…",
                Action::Resume => "Resuming…",
                Action::Cancel => "Cancelling…",
            });
            row.revision = self.serial;
        }
        self.serial
    }

    fn answer(
        &mut self,
        at: &Attempt,
        serial: u64,
        reply: Result<Status, ReadError>,
        now: Instant,
    ) {
        let Some(row) = self.rows.get_mut(at).filter(|r| r.busy == Some(serial)) else {
            return;
        };
        row.busy = None;
        let change = std::mem::take(&mut row.changing);
        let (state, words) = match reply {
            Ok(status) => {
                row.retry.clear();
                let over = matches!(status.state, State::Cancelled | State::Finished);
                let wait = if change {
                    Duration::ZERO
                } else if status.state == State::Resuming {
                    Duration::from_secs(2)
                } else {
                    Duration::from_secs(30)
                };
                row.due = (!over).then_some(now + wait);
                (Some(status), None)
            }
            Err(error) => {
                let words = match error {
                    ReadError::Refused(Refusal::WorkerFinished) => "This worker has finished.",
                    ReadError::Refused(Refusal::WorkerNotFound) => {
                        "This computer no longer has this worker."
                    }
                    ReadError::Refused(Refusal::CampaignWorker) => "This worker is part of a plan.",
                    ref failure => {
                        if !row.retry.has_failed(&()) {
                            log_line!("worker control: {failure}");
                        }
                        if change {
                            row.due = Some(now);
                            "Checking the worker’s state…"
                        } else {
                            row.retry.failed((), now);
                            row.due = row.retry.next();
                            "Can’t check this worker right now."
                        }
                    }
                };
                (None, Some(words))
            }
        };
        if row.status != state || row.words != words {
            row.revision = serial;
            row.status = state;
            row.words = words;
        }
    }
}

fn dispatch(live: &Live, data: &mut Data, at: Attempt, action: Option<Action>) -> bool {
    if !at.valid(data) {
        return false;
    }
    let peer = at.peer(data);
    let Some(route) = live.write_to(data, &at.agent) else {
        return false;
    };
    if route.conn().paired_fingerprint() != at.computer.as_deref()
        || peer.is_some() != at.computer.is_some()
    {
        return false;
    }
    let serial = data.worker_controls.start(&at, action);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let worker = &at.worker;
        let result = if let Some(action) = action {
            let params = ControlParams { worker, action };
            let reply = match peer {
                Some((link, catalog)) => {
                    route
                        .control_worker(&link, &catalog, &params, call_options())
                        .await
                }
                None => {
                    route
                        .call(Op::CoreWorkerControl, &params, call_options())
                        .await
                }
            };
            // A successful change reports the new state, never new permissions.
            wire::read_control_reply(worker, action, reply).map(|result| Status {
                worker: result.worker,
                state: result.state,
                actions: vec![],
                paused_by: None,
                refusal: None,
                cancel_loses: None,
            })
        } else {
            let params = ControlStateParams { worker };
            let op = Op::CoreWorkerControlState;
            let reply = match peer {
                Some((link, catalog)) => {
                    route
                        .conn()
                        .call_details(&link, &catalog, op, &params, call_options())
                        .await
                }
                None => route.read(op, &params, call_options()).await,
            };
            wire::read_control_state_reply(worker, reply)
        };
        out.change(move |data| {
            data.worker_controls
                .answer(&at, serial, result, reader_time())
        });
    });
    true
}

pub(crate) fn change(s: &mut App, at: Attempt, revision: u64, action: Action) -> bool {
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let Some(row) = s.data.worker_controls.row(&at) else {
        return false;
    };
    if s.data.worker_controls.rows.iter().any(|(target, state)| {
        state.changing && target.worker == at.worker && target.computer == at.computer
    }) || !at.writable
        || row.revision != revision
        || !row
            .status
            .as_ref()
            .is_some_and(|status| status.permits(action))
    {
        return false;
    }
    dispatch(live, &mut s.data, at, Some(action))
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let wanted: HashSet<_> = s
        .windows
        .ids()
        .into_iter()
        .filter_map(|window| crate::dialog::work::opened(s, window)?.attempt(s))
        .collect();
    if wanted.is_empty() && s.data.worker_controls.rows.is_empty() {
        return false;
    }
    let now = reader_time();
    let mut changed = false;
    Shown::quiet(&mut s.data.worker_controls)
        .rows
        .retain(|at, row| row.changing || wanted.contains(at));
    for at in wanted {
        if let Some(row) = s.data.worker_controls.row(&at) {
            let Some(due) = row.due else { continue };
            if due > now {
                tx.wake_after(due - now);
                continue;
            }
        }
        changed |= dispatch(live, &mut s.data, at, None);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_pause_asks_only_for_state_and_an_older_read_cannot_restore_buttons() {
        let at = Attempt {
            worker: "bg_one".into(),
            agent: "clio".into(),
            binding: 1,
            receipt: 1,
            writable: true,
            computer: None,
        };
        let mut controls = Controls::default();
        let now = reader_time();
        let status = |state, action| {
            Ok(Status {
                worker: at.worker.clone(),
                state,
                actions: vec![action],
                paused_by: None,
                refusal: None,
                cancel_loses: None,
            })
        };
        let first = controls.start(&at, None);
        controls.answer(&at, first, status(State::Running, Action::Pause), now);
        let stale = controls.start(&at, None);
        let pause = controls.start(&at, Some(Action::Pause));
        controls.answer(&at, stale, status(State::Running, Action::Pause), now);
        assert!(controls.row(&at).unwrap().status.is_none());
        controls.answer(&at, pause, Err(ReadError::Unanswered), now);
        assert_eq!(controls.row(&at).unwrap().due, Some(now));
        let read = controls.start(&at, None);
        controls.answer(&at, read, Err(ReadError::Unanswered), now);
        assert!(controls.row(&at).unwrap().due.unwrap() > now);
        let read = controls.start(&at, None);
        controls.answer(&at, read, status(State::Paused, Action::Resume), now);
        let row = controls.row(&at).unwrap();
        assert!(row.status.as_ref().unwrap().permits(Action::Resume));
        assert!(!row.status.as_ref().unwrap().permits(Action::Pause));
        assert!(!row.changing);
    }
}

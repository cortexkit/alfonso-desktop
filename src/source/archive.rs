//! Archive writes belong to a press; the status reader follows accepted
//! archive operations even when their dialog is not open.

use std::collections::BTreeMap;
use std::sync::Arc;

use alfonso_core::model::Agent;
use alfonso_core::panes::archive::{Phase, Progress};
use alfonso_core::panes::details_dialog::Reading;
use alfonso_core::wire::archive::{
    self as wire, Cancelled, Error, Kind, Password, Stage, Status, Ticket,
};
use alfonso_core::wire::{conn::Conn, outbox, places};
use rune::Tx;

use super::{Data, Live};
use crate::{shown::Shown, state::App};

mod copy;
mod paired;
pub(crate) use copy::{Copy, cancel_card_copy, cancel_copy, copy_from_card, copy_to};
pub(crate) use paired::{Origin, OriginLink, cancel_paired, changed, origin_link, start_paired};

#[derive(Default)]
pub(crate) struct Archives(
    BTreeMap<String, Entry>,
    /// Starts sent to a paired computer whose answer was lost, set aside
    /// while the Alfonso is shown from anywhere else. Each is offered again
    /// only when that same pairing shows the Alfonso again; see
    /// `paired::keep_with_origin`.
    Vec<Entry>,
    #[cfg(test)] pub(crate) Option<Vec<PendingStart>>,
);

#[cfg(test)]
pub(crate) struct PendingStart(String, String, Result<wire::Started, Rejected>);

#[cfg(test)]
pub(crate) fn release_starts(data: &mut Data) {
    for PendingStart(agent, request, result) in data.archives.2.take().unwrap_or_default() {
        finished(data, &agent, &request, result);
    }
}

impl Archives {
    pub(crate) fn get(&self, agent: &str) -> Option<&Entry> {
        self.0.get(agent)
    }

    pub(crate) fn clear_cannot_ask(&mut self, agent: &str) -> bool {
        let Some(entry) = self.0.get_mut(agent).filter(|entry| entry.origin.is_none()) else {
            return false;
        };
        match &mut entry.state {
            State::Rejected(rejection)
                if rejection.retry.is_none() && rejection.error.cannot_ask() =>
            {
                self.0.remove(agent);
                true
            }
            State::Accepted(held) => held.cancel.clear_cannot_ask(&mut held.cancel_key),
            _ => false,
        }
    }

    pub(crate) fn show_rejection(&mut self, agent: Agent, error: Error) {
        self.0.insert(
            agent.id.clone(),
            Entry {
                agent,
                computer: "this computer".into(),
                request: String::new(),
                state: State::Rejected(Rejected { error, retry: None }),
                origin: None,
            },
        );
    }

    pub(crate) fn show_recording(&mut self, agent: Agent, computer: String, held: Accepted) {
        self.insert_accepted(agent, computer, None, held);
    }

    /// Discovery only supplies the identity. Until the status reader confirms
    /// the stage, neither Cancel nor Stop its turn is available.
    pub(crate) fn follow_existing(
        &mut self,
        agent: Agent,
        computer: String,
        origin: Option<Origin>,
        cut: String,
    ) {
        let held = Accepted::new(cut, agent.id.clone());
        self.insert_accepted(agent, computer, origin, held);
    }

    fn insert_accepted(
        &mut self,
        agent: Agent,
        computer: String,
        origin: Option<Origin>,
        held: Accepted,
    ) {
        self.0.insert(
            agent.id.clone(),
            Entry {
                agent,
                computer,
                request: String::new(),
                state: State::Accepted(Box::new(held)),
                origin,
            },
        );
    }

    /// A start of this computer's own whose answer was lost, kept with its
    /// ticket for an explicit retry, as `start` leaves one, for a test.
    #[cfg(test)]
    pub(crate) fn lost_here(&mut self, agent: Agent, request: &str, ticket: Ticket) {
        self.0.insert(
            agent.id.clone(),
            Entry {
                agent,
                computer: "Desk".into(),
                request: request.into(),
                state: State::Rejected(Rejected {
                    error: Error::Unanswered { maybe_sent: true },
                    retry: Some(Protection::Ticket(ticket)),
                }),
                origin: None,
            },
        );
    }

    /// A paired start set aside while its Alfonso is shown from elsewhere,
    /// for a test.
    #[cfg(test)]
    pub(crate) fn set_aside(&self, agent: &str) -> Option<&Entry> {
        self.1.iter().find(|entry| entry.agent.id == agent)
    }
}

pub(crate) struct Entry {
    pub(crate) agent: Agent,
    /// The computer that makes the archive and keeps its file, by name.
    pub(crate) computer: String,
    pub(crate) request: String,
    pub(crate) state: State,
    /// For an archive of an Alfonso a paired computer holds: that computer,
    /// and its link when the start was pressed. Its progress and Cancel go
    /// there whoever holds the Alfonso later. None for this computer's own.
    pub(crate) origin: Option<Origin>,
}

/// A completed archive describes the file, not the current Fonso. A restore
/// on another computer need not have left a Restore dialog on this one.
pub(crate) fn forget_receipt_if_back(s: &mut App, agent: &str) {
    let Some(entry) = s.data.archives.get(agent) else {
        return;
    };
    let State::Accepted(held) = &entry.state else {
        return;
    };
    if held.progress.phase() != Phase::Done
        || matches!(held.copy, Copy::Saving { .. })
        || entry
            .origin
            .as_ref()
            .is_some_and(|origin| paired::cancel_held(&s.data, agent, origin, held))
    {
        return;
    }
    if s.agent(agent)
        .and_then(|a| a.place.as_ref())
        .is_some_and(|place| {
            !place.stale
                && matches!(
                    place.status.as_str(),
                    "held_here" | "held_elsewhere" | "unclaimed"
                )
        })
    {
        Shown::apply(&mut s.data.archives, |entries| {
            entries.0.remove(agent).is_some()
        });
    }
}

pub(crate) fn clear_finished_attempt(s: &mut App, agent: &str) {
    Shown::apply(&mut s.data.archives, |entries| {
        if !entries.0.get(agent).is_some_and(|entry| {
                matches!(&entry.state, State::Accepted(held) if matches!(held.progress.phase(), Phase::Failed { .. } | Phase::Cancelled))
                    || matches!(&entry.state, State::Rejected(rejection) if rejection.retry.is_none())
        }) { return false; }
        entries.0.remove(agent);
        true
    });
}

pub(crate) enum State {
    Starting,
    Rejected(Rejected),
    Accepted(Box<Accepted>),
}

pub(crate) struct Rejected {
    pub(crate) error: Error,
    pub(crate) retry: Option<Protection>,
}

pub(crate) enum Protection {
    AccountKeys,
    Ticket(Ticket),
}

pub(crate) struct Accepted {
    pub(crate) progress: Progress,
    pub(crate) earlier: Vec<Stage>,
    pub(crate) file: Reading<String>,
    pub(crate) copy: Copy,
    pub(crate) cancel: Cancel,
    watching: bool,
    cancel_key: Option<String>,
    /// For an archive on a paired computer: the task that follows it over
    /// that computer's link, and which link and catalog it follows over.
    following: Option<paired::Following>,
    /// A status read is due after a Cancel on a paired computer whose
    /// answer was lost or refused.
    status_due: bool,
    /// How many statuses changed what is shown: a status read asked before
    /// a later one changed it is out of date when it answers.
    heard: u64,
}

#[derive(Default)]
pub(crate) enum Cancel {
    #[default]
    Idle,
    Pending,
    Failed(Error),
}

impl Cancel {
    pub(crate) fn clear_cannot_ask(&mut self, key: &mut Option<String>) -> bool {
        if !matches!(self, Self::Failed(error) if error.cannot_ask()) {
            return false;
        }
        *self = Self::Idle;
        // A later press must not get the same refusal back under its old key.
        *key = None;
        true
    }
}

impl Accepted {
    pub(crate) fn new(cut: String, agent: String) -> Self {
        Self {
            progress: Progress::new(Kind::Archive, cut, agent),
            earlier: Vec::new(),
            file: Reading::Queued,
            copy: Copy::default(),
            cancel: Cancel::default(),
            watching: false,
            cancel_key: None,
            following: None,
            status_due: false,
            heard: 0,
        }
    }

    pub(crate) fn active(&self) -> bool {
        matches!(self.progress.phase(), Phase::Working | Phase::Cancelling)
    }

    pub(crate) fn can_cancel(&self) -> bool {
        self.progress.stage().is_some()
            && self.progress.offers_cancel()
            && !matches!(self.cancel, Cancel::Pending)
    }

    /// The request key of the Cancel pressed under it, which an explicit
    /// retry of the same Cancel sends again.
    pub(crate) fn cancel_key(&self) -> Option<&str> {
        self.cancel_key.as_deref()
    }

    fn advance(&mut self, apply: impl FnOnce(&mut Progress) -> bool) -> bool {
        let earlier = self.progress.stage().cloned();
        if !apply(&mut self.progress) {
            return false;
        }
        if let Some(earlier) = earlier
            && !self.earlier.contains(&earlier)
            && !matches!(earlier, Stage::Releasing { .. })
        {
            self.earlier.push(earlier);
        }
        true
    }

    pub(crate) fn apply(&mut self, status: Status) -> bool {
        self.advance(|progress| progress.apply_status(status))
    }
}

pub(crate) enum Start {
    AccountKeys,
    Password(Password),
    Retry,
}

pub(super) fn local(live: &Live) -> Option<Conn> {
    live.consumer
        .get()
        .map(|consumer| Conn::Here(Arc::clone(consumer)))
}

pub(super) fn disconnected() -> Error {
    Error::Unanswered { maybe_sent: false }
}

fn rejected(error: Error, protection: Protection, was_uncertain: bool) -> Rejected {
    // A reply that the retry never left does not resolve the older attempt.
    let retry = (error.may_have_landed() || (was_uncertain && error == disconnected()))
        .then_some(protection);
    Rejected { error, retry }
}

fn password_rejected(error: wire::PasswordStartError) -> Rejected {
    Rejected {
        error: error.error,
        retry: error.ticket_to_keep.map(Protection::Ticket),
    }
}

/// A pending start is kept outside the form. Closing it must neither lose
/// an unanswered request key nor cause a second start.
pub(crate) fn start(s: &mut App, agent: Agent, computer: String, start: Start, tx: &mut Tx) {
    let id = agent.id.clone();
    let (request, request_kind) = match start {
        Start::Retry => {
            let Some(entry) = Shown::quiet(&mut s.data.archives).0.get_mut(&id) else {
                return;
            };
            // A retry here repeats only this computer's own attempt.
            if entry.origin.is_some() {
                return;
            }
            let State::Rejected(rejection) = &mut entry.state else {
                return;
            };
            let Some(retry) = rejection.retry.take() else {
                return;
            };
            (
                entry.request.clone(),
                StartRequest::Protection {
                    protection: retry,
                    was_uncertain: true,
                },
            )
        }
        Start::AccountKeys => (
            outbox::new_id(),
            StartRequest::Protection {
                protection: Protection::AccountKeys,
                was_uncertain: false,
            },
        ),
        Start::Password(password) => (outbox::new_id(), StartRequest::Password(password)),
    };
    s.data.archives.0.insert(
        id.clone(),
        Entry {
            agent,
            computer,
            request: request.clone(),
            state: State::Starting,
            origin: None,
        },
    );
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let result = recorded::start(calls, &id, &request, request_kind);
        if let Some(held) = &mut Shown::quiet(&mut s.data.archives).2 {
            held.push(PendingStart(id, request, result));
        } else {
            finished(&mut s.data, &id, &request, result);
        }
        tx.instant();
        return;
    }
    if let Some((live, conn)) = s.live.as_ref().and_then(|live| Some((live, local(live)?))) {
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let result = match request_kind {
                StartRequest::Password(password) => {
                    wire::start_archive_with_password(&conn, &id, &request, password)
                        .await
                        .map_err(password_rejected)
                }
                StartRequest::Protection {
                    protection,
                    was_uncertain,
                } => {
                    let ticket = match &protection {
                        Protection::AccountKeys => None,
                        Protection::Ticket(ticket) => Some(ticket),
                    };
                    wire::start_archive(&conn, &id, &request, ticket)
                        .await
                        .map_err(|error| rejected(error, protection, was_uncertain))
                }
            };
            out.change(move |data| finished(data, &id, &request, result));
        });
    } else {
        let retry = match request_kind {
            StartRequest::Protection {
                protection,
                was_uncertain: true,
            } => Some(protection),
            _ => None,
        };
        finished(
            &mut s.data,
            &id,
            &request,
            Err(Rejected {
                error: disconnected(),
                retry,
            }),
        );
    }
    tx.instant();
}

enum StartRequest {
    Password(Password),
    Protection {
        protection: Protection,
        was_uncertain: bool,
    },
}

fn finished(data: &mut Data, id: &str, request: &str, result: Result<wire::Started, Rejected>) {
    if result
        .as_ref()
        .is_err_and(|rejection| rejection.error.cannot_ask())
    {
        data.operator_prompt_after_refusal(true);
    }
    Shown::apply(&mut data.archives, |entries| {
        let Some(entry) = entries.0.get_mut(id).filter(|entry| {
            entry.request == request
                && entry.origin.is_none()
                && matches!(entry.state, State::Starting)
        }) else {
            return false;
        };
        entry.state = match result {
            Ok(started) => State::Accepted(Box::new(Accepted::new(started.cut_id, id.to_owned()))),
            Err(rejection) => State::Rejected(rejection),
        };
        true
    });
}

fn accepted<'a>(entries: &'a mut Archives, agent: &str, cut: &str) -> Option<&'a mut Accepted> {
    let State::Accepted(held) = &mut entries.0.get_mut(agent)?.state else {
        return None;
    };
    (held.progress.cut_id == cut).then_some(held)
}

pub(crate) fn frame(data: &mut Data, agent: &str, cut: &str, status: Status) {
    Shown::apply(&mut data.archives, |entries| {
        accepted(entries, agent, cut).is_some_and(|held| held.apply(status))
    });
}

/// A completed operation reads the Alfonso's location to find its file only
/// while the step is visible. An active operation keeps its status reader.
/// An archive on a paired computer is followed there instead, and its file
/// is never looked for here.
pub(crate) fn poll(s: &mut App, visible: Option<&str>) {
    paired::keep_with_origin(s);
    paired::follow(s);
    let plans: Vec<_> = s
        .data
        .archives
        .0
        .iter()
        .filter(|(_, entry)| entry.origin.is_none())
        .filter_map(|(id, entry)| {
            let State::Accepted(held) = &entry.state else {
                return None;
            };
            if held.active() && !held.watching {
                Some((id.clone(), held.progress.cut_id.clone(), true))
            } else if visible == Some(id.as_str())
                && held.progress.phase() == Phase::Done
                && held.file == Reading::Queued
            {
                Some((id.clone(), held.progress.cut_id.clone(), false))
            } else {
                None
            }
        })
        .collect();
    for (agent, cut, watch) in plans {
        #[cfg(test)]
        if let Some(calls) = &mut s.data.agent_dialogs.calls {
            let result = if watch {
                let result = recorded::status(calls, &cut);
                accepted(Shown::quiet(&mut s.data.archives), &agent, &cut)
                    .unwrap()
                    .watching = true;
                if let Ok(status) = result {
                    frame(&mut s.data, &agent, &cut, status);
                }
                s.wake_for_poll();
                continue;
            } else {
                recorded::file(calls, &agent)
            };
            file_answer(&mut s.data, &agent, &cut, result);
            continue;
        }
        let Some((live, conn)) = s.live.as_ref().and_then(|live| Some((live, local(live)?))) else {
            continue;
        };
        let held = accepted(Shown::quiet(&mut s.data.archives), &agent, &cut).unwrap();
        let out = live.out.clone();
        if watch {
            held.watching = true;
            live.runtime.spawn(async move {
                watch_cut(&conn, Kind::Archive, &agent, &cut, |status| {
                    let (agent, cut) = (agent.clone(), cut.clone());
                    out.change(move |data| frame(data, &agent, &cut, status));
                })
                .await;
            });
        } else {
            held.file.start();
            live.runtime.spawn(async move {
                let result = places::archive_at(&conn, &agent).await;
                out.change(move |data| file_answer(data, &agent, &cut, result));
            });
        }
    }
}

fn file_answer(data: &mut Data, agent: &str, cut: &str, file: Option<String>) {
    Shown::apply(&mut data.archives, |entries| {
        let Some(held) = accepted(entries, agent, cut) else {
            return false;
        };
        held.file.finish(file.ok_or(()));
        true
    });
}

pub(crate) fn retry_file(s: &mut App, agent: &str) {
    Shown::apply(&mut s.data.archives, |entries| {
        let Some(entry) = entries.0.get_mut(agent) else {
            return false;
        };
        let State::Accepted(held) = &mut entry.state else {
            return false;
        };
        if held.file != Reading::Failed {
            return false;
        }
        held.file = Reading::Queued;
        true
    });
    s.wake_for_poll();
}

pub(super) async fn watch_cut(
    conn: &Conn,
    kind: Kind,
    agent: &str,
    cut: &str,
    emit: impl FnMut(Status),
) {
    wire::follow(
        agent,
        cut,
        || wire::status(conn, kind, cut),
        || wire::watch(conn, kind, cut),
        emit,
    )
    .await;
}

pub(crate) fn cancel(s: &mut App, agent: String, cut: String, tx: &mut Tx) {
    // A paired computer's archive is cancelled there (`cancel_paired`).
    if paired::origin_of(&s.data.archives, &agent).is_some() {
        return;
    }
    let Some(held) = accepted(&mut s.data.archives, &agent, &cut).filter(|held| held.can_cancel())
    else {
        return;
    };
    held.cancel = Cancel::Pending;
    let key = held.cancel_key.get_or_insert_with(outbox::new_id).clone();
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let result = recorded::cancel(calls, &cut, &key);
        cancelled(&mut s.data, &agent, &cut, result);
        tx.instant();
        return;
    }
    if let Some((live, conn)) = s.live.as_ref().and_then(|live| Some((live, local(live)?))) {
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let result = wire::cancel(&conn, Kind::Archive, &cut, &key).await;
            let status_due = result.is_err();
            out.change({
                let (agent, cut) = (agent.clone(), cut.clone());
                move |data| cancelled(data, &agent, &cut, result)
            });
            if status_due && let Ok(status) = wire::status(&conn, Kind::Archive, &cut).await {
                out.change(move |data| frame(data, &agent, &cut, status));
            }
        });
    } else {
        cancelled(&mut s.data, &agent, &cut, Err(disconnected()));
    }
    tx.instant();
}

fn cancelled(data: &mut Data, agent: &str, cut: &str, result: Result<Cancelled, Error>) {
    if result.as_ref().is_err_and(Error::cannot_ask) {
        data.operator_prompt_after_refusal(true);
    }
    Shown::apply(&mut data.archives, |entries| {
        let Some(held) = accepted(entries, agent, cut) else {
            return false;
        };
        held.cancel = match result {
            Ok(reply) => {
                held.advance(|progress| progress.apply_cancel(reply));
                Cancel::Idle
            }
            Err(error) => {
                if let Error::Refused(refusal) = &error {
                    held.progress.apply_cancel_refusal(refusal);
                }
                Cancel::Failed(error)
            }
        };
        true
    });
}

#[cfg(test)]
mod recorded;

//! Typed requests for the receiving page. The caller that supplies Mail also
//! takes these requests and delivers the matching replies on the app thread.
//! This module never makes its own service connection.

mod live;
pub(super) use live::catalog;
pub(crate) use live::poll;

use std::collections::{BTreeMap, HashMap};

use alfonso_core::panes::details_dialog::{
    mail::{
        Addresses, Answer, Assignments, Commit, Facts, GapSeen, Outcome, Overview, Read, Refusal,
        Request, Revision, Source, SourceRead, Sources,
    },
    shown_source::ShownSource,
};
use rune::Tx;

use crate::shown::{Shown, ShownBy};
use crate::state::{App, WindowId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub ticket: u64,
    pub agent: String,
    pub request: Request,
}

/// A form to open in Sign-ins & keys, not authorization to save a sign-in.
/// That form's own gate still decides whether the sign-in may start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInIntent {
    pub agent: String,
    pub assignment: Revision,
    pub expected_address: String,
    pub credential: Option<String>,
}

pub enum SignInAnswer {
    ExpectedMailbox,
    AnotherMailbox,
    Closed,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Sent {
    Sending(Commit),
    Checking(Commit),
    Refreshing(Commit),
}

impl Sent {
    fn commit(&self) -> &Commit {
        match self {
            Self::Sending(commit) | Self::Checking(commit) | Self::Refreshing(commit) => commit,
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Inbox {
    pub assignments: Read<Assignments>,
    sources: Sources,
    pub overview: Option<Overview>,
    pub addresses: Addresses,
    pub facts: Facts,
    assignments_stamp: u64,
    pub sent: Option<Sent>,
    pub result: Option<(String, Outcome)>,
    pub gaps: Vec<GapSeen>,
    pub gap_failure: Option<Refusal>,
    pub wrong_mailbox: Option<SignInIntent>,
}

impl Inbox {
    pub(crate) fn lift_facts(&self) -> Facts {
        Facts {
            overview: self.assignments_stamp,
            addresses: 0,
        }
    }

    pub fn addresses_read(&self) -> bool {
        !matches!(self.sources.gmail, Read::Unread) && !matches!(self.sources.apple, Read::Unread)
    }

    pub fn address_failed(&self) -> bool {
        matches!(self.sources.gmail, Read::Failed(_))
            || matches!(self.sources.apple, Read::Failed(_))
    }
}

#[derive(Default)]
pub struct Data {
    available: Shown<bool>,
    inboxes: ShownBy<String, HashMap<String, Inbox>>,
    serial: u64,
    queued: Vec<Call>,
    flight: BTreeMap<u64, (Call, Option<WindowId>)>,
    sign_in: Option<SignInIntent>,
    sign_in_windows: HashMap<WindowId, SignInIntent>,
    transport: live::Transport,
}

impl Data {
    /// There is one offer for the receiving page, regardless of how many
    /// independent sources have answered or how many windows are open.
    pub fn offer(&mut self, available: bool) {
        if *self.available != available {
            *self.available = available;
        }
    }

    pub fn available(&self) -> bool {
        *self.available
    }

    pub(crate) fn wants_directory(&self) -> bool {
        self.available() && self.transport.connected()
    }

    pub(crate) fn inbox(&self, agent: &str) -> Option<&Inbox> {
        ShownBy::of(&self.inboxes, agent).get(agent)
    }

    fn revise(&mut self, agent: &str, change: impl FnOnce(&mut Inbox) -> bool) {
        ShownBy::apply_key(&mut self.inboxes, agent, |inboxes| {
            change(inboxes.entry(agent.into()).or_default())
        });
    }

    /// The caller takes each dispatch once. A failed dispatch is answered just
    /// like a lost reply and must not cause the request to be sent again.
    pub fn take_requests(&mut self) -> Vec<Call> {
        std::mem::take(&mut self.queued)
    }

    pub fn take_sign_in(&mut self) -> Option<SignInIntent> {
        self.sign_in.take()
    }

    pub(crate) fn sign_in_here(&mut self, window: Option<WindowId>) {
        if self.transport.connected()
            && let Some((window, intent)) = window.zip(self.take_sign_in())
        {
            self.sign_in_windows.insert(window, intent);
        }
    }

    pub(crate) fn sign_in_waits(&self, window: WindowId) -> Option<&SignInIntent> {
        self.transport
            .connected()
            .then(|| self.sign_in_windows.get(&window))
            .flatten()
    }

    pub(crate) fn take_sign_in_for(&mut self, window: WindowId) -> Option<SignInIntent> {
        self.sign_in_windows.remove(&window)
    }

    pub(crate) fn retain_sign_in_windows(&mut self, exists: impl Fn(WindowId) -> bool) {
        self.sign_in_windows.retain(|window, _| exists(*window));
    }

    pub(crate) fn ask_sign_in(&mut self, intent: SignInIntent) {
        self.sign_in = Some(intent);
    }

    pub fn sign_in_answer(&mut self, intent: SignInIntent, answer: SignInAnswer) {
        if self
            .inbox(&intent.agent)
            .and_then(|inbox| inbox.overview.as_ref())
            .and_then(|overview| overview.assignment(&intent.assignment.assignment_id))
            .is_none_or(|row| {
                row.key != intent.assignment || row.mailbox.address != intent.expected_address
            })
        {
            return;
        }
        match answer {
            SignInAnswer::Closed => {}
            SignInAnswer::ExpectedMailbox => {
                self.revise(&intent.agent, |inbox| inbox.wrong_mailbox.take().is_some());
                self.addresses(&intent.agent);
            }
            SignInAnswer::AnotherMailbox => {
                self.revise(&intent.agent.clone(), |inbox| {
                    let current = inbox
                        .overview
                        .as_ref()
                        .and_then(|overview| overview.assignment(&intent.assignment.assignment_id));
                    if current.is_some_and(|row| {
                        row.key == intent.assignment
                            && row.mailbox.address == intent.expected_address
                    }) && inbox.wrong_mailbox.as_ref() != Some(&intent)
                    {
                        inbox.wrong_mailbox = Some(intent);
                        true
                    } else {
                        false
                    }
                });
            }
        }
    }

    pub(crate) fn send(&mut self, agent: &str, request: Request, window: Option<WindowId>) -> u64 {
        self.serial += 1;
        let call = Call {
            ticket: self.serial,
            agent: agent.into(),
            request,
        };
        self.flight.insert(call.ticket, (call.clone(), window));
        self.queued.push(call);
        self.serial
    }

    fn read(&mut self, agent: &str, request: Request) {
        if !self
            .flight
            .values()
            .any(|(call, _)| call.agent == agent && call.request == request)
        {
            self.send(agent, request, None);
        }
    }

    pub(crate) fn overview(&mut self, agent: &str) {
        self.read(
            agent,
            Request::Overview {
                agent: agent.into(),
            },
        );
    }

    pub(crate) fn replace_reads(&mut self, agent: &str) {
        // A read already on its way when a review ends may have read before
        // the change. It cannot settle the window's wait for the new overview.
        self.retire_reads(agent, true, None);
        self.overview(agent);
        self.addresses(agent);
    }

    fn retire_reads(&mut self, agent: &str, overview: bool, source: Option<Source>) {
        let superseded = |call: &Call| {
            call.agent == agent
                && match call.request {
                    Request::Overview { .. } => overview,
                    Request::Addresses { source: one, .. } => {
                        source.is_none_or(|source| source == one)
                    }
                    _ => false,
                }
        };
        self.queued.retain(|call| !superseded(call));
        self.flight.retain(|_, (call, _)| !superseded(call));
    }

    pub(crate) fn addresses(&mut self, agent: &str) {
        for source in [Source::Gmail, Source::AppleMail] {
            self.addresses_from(agent, source);
        }
    }

    fn addresses_from(&mut self, agent: &str, source: Source) {
        self.read(
            agent,
            Request::Addresses {
                agent: agent.into(),
                source,
            },
        );
    }

    pub(crate) fn commit(&mut self, agent: &str, commit: Commit) {
        self.revise(agent, |inbox| {
            inbox.sent = Some(Sent::Sending(commit.clone()));
            inbox.result = None;
            true
        });
        self.send(agent, Request::Commit(commit), None);
    }

    pub(crate) fn dismiss_gap(&mut self, agent: &str, gap: GapSeen) {
        self.revise(agent, |inbox| {
            inbox.gap_failure = None;
            inbox.gaps.push(gap.clone());
            true
        });
        self.send(agent, Request::GapSeen(gap), None);
    }

    pub(crate) fn assignment_answer(&mut self, agent: &str, answer: Result<Assignments, Refusal>) {
        self.revise(agent, |inbox| {
            let mut changed = inbox.assignments.hold(answer);
            if changed {
                inbox.assignments_stamp += 1;
                inbox.facts.overview += 1;
                inbox.overview = inbox
                    .sources
                    .join(&inbox.assignments, inbox.overview.as_ref());
            }
            if inbox.assignments.known() && matches!(inbox.sent, Some(Sent::Refreshing(_))) {
                inbox.sent = None;
                changed = true;
            }
            changed
        });
    }

    pub(crate) fn source_answer(
        &mut self,
        agent: &str,
        source: Source,
        answer: Result<SourceRead, Refusal>,
    ) {
        self.revise(agent, |inbox| {
            if inbox.sources.get_mut(source).hold(answer) {
                inbox.facts.addresses += 1;
                let read = inbox.sources.get(source);
                if read.known() {
                    let rows = inbox.assignments.last();
                    inbox.gaps.retain(|pending| {
                        let pertains = rows.is_some_and(|rows| rows.rows.iter().any(|row| {
                            row.key == pending.assignment && row.mailbox.source == source
                        }));
                        !pertains || read.last().is_some_and(|read| read.checks.iter().any(|check| {
                            check.key == pending.assignment && check.problems.iter().any(|problem| {
                                matches!(problem, alfonso_core::panes::details_dialog::mail::Status::Missed(gap) if gap.id == pending.gap_id)
                            })
                        }))
                    });
                }
                let addresses = inbox.sources.addresses();
                if inbox.addresses != addresses {
                    inbox.addresses = addresses;
                }
                let joined = inbox
                    .sources
                    .join(&inbox.assignments, inbox.overview.as_ref());
                if inbox.overview != joined {
                    inbox.facts.overview += 1;
                    inbox.overview = joined;
                }
                true
            } else {
                false
            }
        });
    }

    fn outcome(&mut self, agent: &str, request_id: &str, outcome: Outcome, dispatch: bool) {
        let Some(sent) = self
            .inbox(agent)
            .and_then(|inbox| inbox.sent.as_ref())
            .cloned()
        else {
            return;
        };
        if sent.commit().request_id != request_id {
            return;
        }
        let commit = sent.commit().clone();
        self.revise(agent, |inbox| {
            let next = match outcome {
                Outcome::Unknown => Some(Sent::Checking(commit)),
                Outcome::Done => Some(Sent::Refreshing(commit)),
                Outcome::NotDone(_) => None,
            };
            let result = Some((request_id.to_owned(), outcome.clone()));
            let changed = inbox.sent != next || inbox.result != result;
            inbox.sent = next;
            inbox.result = result;
            changed
        });
        match outcome {
            Outcome::Unknown if dispatch => self.read(
                agent,
                Request::Result {
                    request_id: request_id.into(),
                },
            ),
            Outcome::Unknown => {}
            Outcome::Done | Outcome::NotDone(_) => self.replace_reads(agent),
        }
    }
}

pub(crate) fn held_here(s: &App, agent: &str) -> bool {
    matches!(s.data.shown_source(agent), ShownSource::Local)
}

/// A notice says only to read again. It cannot confirm a commit. A lookup
/// is retried on such a notice, but a commit never is.
pub fn refresh(s: &mut App, agent: &str) {
    if s.data.mail.available() && held_here(s, agent) {
        if let Some(Sent::Checking(commit)) = s
            .data
            .mail
            .inbox(agent)
            .and_then(|inbox| inbox.sent.as_ref())
        {
            let request_id = commit.request_id.clone();
            s.data.mail.read(agent, Request::Result { request_id });
        }
        s.data.mail.overview(agent);
        s.data.mail.addresses(agent);
    }
}

pub fn reply(s: &mut App, ticket: u64, answer: Answer, tx: &mut Tx) {
    let Some((call, window)) = s.data.mail.flight.remove(&ticket) else {
        return;
    };
    let agent = &call.agent;
    match (call.request, answer) {
        (Request::Overview { .. }, Answer::Overview(answer)) => {
            s.data.mail.assignment_answer(agent, answer)
        }
        (Request::Addresses { source, .. }, Answer::Addresses(answer)) => {
            s.data.mail.source_answer(agent, source, answer)
        }
        (Request::Prepare(request), Answer::Prepared(answer)) => {
            if let Some(window) = window {
                if request.change == alfonso_core::panes::details_dialog::mail::Change::LiftLimit {
                    crate::dialog::persona_config::mail_limit::prepared(s, window, ticket, *answer);
                } else {
                    crate::dialog::details::mail_prepared(s, window, ticket, *answer);
                }
            }
        }
        (Request::Commit(commit), answer) => {
            let outcome = if let Answer::Commit(outcome) = answer {
                outcome
            } else {
                Outcome::Unknown
            };
            s.data
                .mail
                .outcome(agent, &commit.request_id, outcome, true);
        }
        (Request::Result { request_id }, Answer::Result(outcome)) => {
            s.data.mail.outcome(agent, &request_id, outcome, false)
        }
        (Request::GapSeen(gap), Answer::GapSeen(answer)) => {
            if let Err(refusal) = answer {
                s.data.mail.revise(agent, |inbox| {
                    inbox.gaps.retain(|pending| *pending != gap);
                    inbox.gap_failure = Some(refusal);
                    true
                });
            }
            s.data.mail.addresses(agent);
        }
        _ => {}
    }
    tx.instant();
}

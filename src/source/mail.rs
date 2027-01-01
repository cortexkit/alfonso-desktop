//! Typed requests for the receiving page. The caller that supplies Mail also
//! takes these requests and delivers the matching replies on the app thread.
//! This module never makes its own service connection.

pub(crate) mod live;
mod result;
pub(super) use live::catalog;
pub(crate) use live::poll;
pub(crate) use result::check_again;

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use alfonso_core::panes::details_dialog::{
    mail::{
        Addresses, Answer, Assignment, Assignments, Commit, Facts, GapSeen, Outcome, Overview,
        Read, Refusal, Request, ResultCheck, Revision, Source, SourceRead, Sources,
    },
    shown_source::ShownSource,
};
use alfonso_core::wire::permission_setup::mail::Answer as PermissionAnswer;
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
    Checking(Commit, ResultCheck),
    Uncertain(Commit),
    Refreshing(Commit),
}

impl Sent {
    fn commit(&self) -> &Commit {
        match self {
            Self::Sending(commit)
            | Self::Checking(commit, _)
            | Self::Uncertain(commit)
            | Self::Refreshing(commit) => commit,
        }
    }

    pub(crate) fn for_request(&self, id: &str) -> bool {
        self.commit().request_id == id
    }

    pub(crate) fn result_words(&self) -> Option<&'static str> {
        use alfonso_core::panes::details_dialog::mail::{RESULT_UNKNOWN, UNCERTAIN};
        match self {
            Self::Checking(..) => Some(UNCERTAIN),
            Self::Uncertain(_) => Some(RESULT_UNKNOWN),
            _ => None,
        }
    }

    pub(crate) fn check_action(&self) -> Option<(&str, bool)> {
        match self {
            Self::Uncertain(commit) => Some((&commit.request_id, true)),
            Self::Checking(commit, check) if check.is_manual() => Some((&commit.request_id, false)),
            _ => None,
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Inbox {
    pub assignments: Read<Assignments>,
    /// The last answer was that this computer can't reach the main one.
    pub offline: bool,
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
    automation: HashMap<String, Automation>,
    picker_automation: HashMap<WindowId, Automation>,
    pub(crate) apple_permission: Option<PickerPermission>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PickerPermission {
    pub computer: String,
    pub answer: PermissionAnswer,
    stamp: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum AutomationTarget {
    Assignment(Box<Assignment>),
    Picker(PickerPermission),
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Automation {
    drawn: AutomationTarget,
    pub(crate) ticket: u64,
    opening: String,
    pub(crate) reply: Option<PermissionAnswer>,
}

pub(crate) fn same_row(current: &Assignment, drawn: &Assignment) -> bool {
    current.key == drawn.key && current.state == drawn.state && current.mailbox == drawn.mailbox
}

impl Inbox {
    pub(crate) fn automation(&self, row: &Assignment) -> Option<&Automation> {
        self.automation
            .get(&row.key.assignment_id)
            .filter(|press| matches!(&press.drawn, AutomationTarget::Assignment(drawn) if same_row(row, drawn)))
    }

    pub(crate) fn picker_automation(&self, window: WindowId, opening: &str) -> Option<&Automation> {
        self.picker_automation
            .get(&window)
            .filter(|press| press.opening == opening)
    }

    fn keep_automation(&mut self) {
        self.automation.retain(|id, press| {
            self.overview
                .as_ref()
                .and_then(|overview| overview.assignment(id))
                .is_some_and(|row| matches!(&press.drawn, AutomationTarget::Assignment(drawn) if same_row(row, drawn)))
        });
    }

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
    result_visits: HashMap<WindowId, String>,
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
        self.result_visits.retain(|window, _| exists(*window));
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

    pub(crate) fn reopen_addresses(&mut self, agent: &str, window: WindowId) {
        self.revise(agent, |inbox| {
            inbox.picker_automation.remove(&window).is_some()
        });
        self.retire_reads(agent, false, None);
        self.addresses(agent);
    }

    pub(crate) fn addresses_from(&mut self, agent: &str, source: Source) {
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

    pub(crate) fn ask_automation(
        &mut self,
        agent: &str,
        opening: String,
        drawn: AutomationTarget,
        window: WindowId,
        request: Request,
    ) {
        let ticket = self.send(agent, request, Some(window));
        self.record_automation(
            agent,
            window,
            Automation {
                drawn,
                ticket,
                opening,
                reply: None,
            },
        );
    }

    fn record_automation(&mut self, agent: &str, window: WindowId, press: Automation) {
        self.revise(agent, |inbox| {
            match &press.drawn {
                AutomationTarget::Assignment(row) => {
                    inbox
                        .automation
                        .insert(row.key.assignment_id.clone(), press);
                    inbox.facts.overview += 1;
                }
                AutomationTarget::Picker(_) => {
                    inbox.picker_automation.insert(window, press);
                }
            }
            true
        });
    }

    pub(crate) fn sample_picker_reply(
        &mut self,
        agent: &str,
        window: WindowId,
        opening: String,
        reply: PermissionAnswer,
    ) {
        if let Some(permission) = self
            .inbox(agent)
            .and_then(|inbox| inbox.apple_permission.clone())
        {
            self.record_automation(
                agent,
                window,
                Automation {
                    drawn: AutomationTarget::Picker(permission),
                    ticket: 0,
                    opening,
                    reply: Some(reply),
                },
            );
        }
    }

    fn finish_automation(&mut self, agent: &str, ticket: u64, reply: Option<PermissionAnswer>) {
        self.revise(agent, |inbox| {
            if let Some((&window, press)) = inbox
                .picker_automation
                .iter_mut()
                .find(|(_, press)| press.ticket == ticket)
            {
                return match reply {
                    Some(reply) if press.reply != Some(reply) => {
                        press.reply = Some(reply);
                        true
                    }
                    Some(_) => false,
                    None => inbox.picker_automation.remove(&window).is_some(),
                };
            }
            let Some((id, press)) = inbox
                .automation
                .iter_mut()
                .find(|(_, press)| press.ticket == ticket)
            else {
                return false;
            };
            match reply {
                Some(reply) if press.reply != Some(reply) => press.reply = Some(reply),
                Some(_) => return false,
                None => {
                    let id = id.clone();
                    inbox.automation.remove(&id);
                }
            }
            inbox.facts.overview += 1;
            true
        });
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn automation_mail_opened(&mut self, agent: &str, ticket: u64) {
        if self.inbox(agent).is_some_and(|inbox| {
            inbox.automation.values().any(|press| {
                press.ticket == ticket && press.reply == Some(PermissionAnswer::MailClosed)
            })
        }) {
            self.finish_automation(agent, ticket, Some(PermissionAnswer::NotRequested));
        }
    }

    pub(crate) fn assignment_answer(&mut self, agent: &str, answer: Result<Assignments, Refusal>) {
        self.revise(agent, |inbox| {
            let offline = matches!(answer, Err(Refusal::Offline));
            let other = std::mem::replace(&mut inbox.offline, offline) != offline;
            let mut changed = inbox.assignments.hold(answer);
            if changed {
                inbox.assignments_stamp += 1;
                inbox.facts.overview += 1;
                inbox.overview = inbox
                    .sources
                    .join(&inbox.assignments, inbox.overview.as_ref());
                inbox.keep_automation();
            }
            if let Read::Known(current) = &inbox.assignments {
                let done = match &inbox.sent {
                    Some(Sent::Refreshing(_)) => true,
                    // An answer that got lost or can't be read mustn't hold
                    // the page once the list shows what it would have said.
                    Some(Sent::Checking(commit, _) | Sent::Uncertain(commit))
                        if commit.stands_in(current) =>
                    {
                        inbox.result = Some((commit.request_id.clone(), Outcome::Done));
                        true
                    }
                    _ => false,
                };
                if done {
                    inbox.sent = None;
                    changed = true;
                }
            }
            changed | other
        });
    }

    pub(crate) fn source_answer(
        &mut self,
        agent: &str,
        source: Source,
        answer: Result<SourceRead, Refusal>,
    ) {
        self.source_answer_with_permission(agent, source, answer, None);
    }

    pub(crate) fn source_answer_with_permission(
        &mut self,
        agent: &str,
        source: Source,
        answer: Result<SourceRead, Refusal>,
        permission: Option<(String, PermissionAnswer)>,
    ) {
        self.revise(agent, |inbox| {
            // A fresh answer for the address gives another chance to ask after
            // Mail was closed, even when the permission state itself is unchanged.
            let before = inbox.automation.len();
            if source == Source::AppleMail && let Ok(read) = &answer {
                inbox.automation.retain(|_, press| {
                    press.reply != Some(PermissionAnswer::MailClosed)
                        || !matches!(&press.drawn, AutomationTarget::Assignment(row) if read.checks.iter().any(|check| check.key == row.key))
                });
            }
            let retry = inbox.automation.len() != before;
            if retry {
                inbox.facts.overview += 1;
            }
            // A successful source read supersedes the last instruction from
            // the permission request, even with no picker currently open.
            let picker_cleared = source == Source::AppleMail
                && !inbox.picker_automation.is_empty()
                && (permission.as_ref().is_some_and(|(_, answer)| *answer == PermissionAnswer::Granted)
                    || (permission.is_none()
                        && answer.as_ref().is_ok_and(|read| read.addresses.incomplete.is_empty())));
            if picker_cleared {
                inbox.picker_automation.clear();
            }
            let permission_changed = source == Source::AppleMail
                && inbox.apple_permission.as_ref().map(|one| (&one.computer, one.answer))
                    != permission.as_ref().map(|(computer, answer)| (computer, *answer));
            let mut answer = answer;
            if permission.is_some() && let Ok(read) = &mut answer {
                // This refusal has its own row or note. A different source on
                // the same computer can still contribute its general note.
                read.addresses.incomplete.clear();
            }
            if permission_changed {
                inbox.apple_permission = permission.map(|(computer, answer)| PickerPermission {
                    computer,
                    answer,
                    stamp: inbox.facts.addresses + 1,
                });
            }
            if inbox.sources.get_mut(source).hold(answer) || permission_changed {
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
                    inbox.keep_automation();
                }
                true
            } else {
                retry || picker_cleared
            }
        });
    }

    fn outcome(&mut self, agent: &str, request_id: &str, outcome: Outcome, now: Instant) {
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
                Outcome::Unknown => Some(match sent {
                    Sent::Sending(_) => Sent::Checking(commit, ResultCheck::automatic(now)),
                    Sent::Checking(_, check) => match check.unanswered(now) {
                        Some(check) => Sent::Checking(commit, check),
                        None => Sent::Uncertain(commit),
                    },
                    Sent::Uncertain(_) | Sent::Refreshing(_) => return false,
                }),
                Outcome::Done => Some(Sent::Refreshing(commit)),
                Outcome::NotDone(_) => None,
            };
            let result = Some((request_id.to_owned(), outcome.clone()));
            let changed = inbox.sent != next || inbox.result != result;
            inbox.sent = next;
            inbox.result = result;
            changed
        });
        if outcome != Outcome::Unknown {
            self.replace_reads(agent);
        } else if matches!(
            self.inbox(agent).and_then(|inbox| inbox.sent.as_ref()),
            Some(Sent::Uncertain(_))
        ) {
            self.overview(agent);
        }
    }
}

pub(crate) fn held_here(s: &App, agent: &str) -> bool {
    matches!(s.data.shown_source(agent), ShownSource::Local)
}

pub(crate) fn automation_epoch(s: &App) -> Option<u64> {
    s.live
        .as_ref()
        .and_then(|live| live.consumer.get())
        .map(|consumer| consumer.current_epoch())
        .filter(|epoch| *epoch != 0)
}

#[cfg(target_os = "macos")]
pub(crate) fn open_apple_mail(s: &App, follow: Option<(&str, u64)>) {
    let result = alfonso_open_with::open_app(std::path::Path::new("/System/Applications/Mail.app"));
    if let Some((agent, ticket)) = follow
        && let Some(live) = s.live.as_ref()
    {
        let agent = agent.to_owned();
        let out = live.out.clone();
        live.runtime.spawn_blocking(move || {
            if let Ok(Ok(())) = result.recv_timeout(std::time::Duration::from_secs(10)) {
                out.change(move |data| data.mail.automation_mail_opened(&agent, ticket));
            }
        });
    }
}

/// A notice says only to read the current assignments and sources again.
pub fn refresh(s: &mut App, agent: &str) {
    if s.data.mail.available() && held_here(s, agent) {
        s.data.mail.overview(agent);
        s.data.mail.addresses(agent);
    }
}

pub fn reply(s: &mut App, ticket: u64, answer: Answer, tx: &mut Tx) {
    let Some((call, window)) = s.data.mail.flight.remove(&ticket) else {
        return;
    };
    let agent = &call.agent;
    let now = crate::gate::now(s);
    match (call.request, answer) {
        (Request::Overview { .. }, Answer::Overview(answer)) => {
            s.data.mail.assignment_answer(agent, answer)
        }
        (Request::Addresses { source, .. }, Answer::Addresses(answer)) => {
            s.data.mail.source_answer(agent, source, answer)
        }
        (
            Request::Addresses {
                source: Source::AppleMail,
                ..
            },
            Answer::AppleAddresses {
                read,
                computer,
                permission,
            },
        ) => {
            s.data.mail.source_answer_with_permission(
                agent,
                Source::AppleMail,
                Ok(read),
                Some((computer, permission)),
            );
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
            s.data.mail.outcome(agent, &commit.request_id, outcome, now);
        }
        (Request::Result { request_id }, Answer::Result(outcome)) => {
            s.data.mail.outcome(agent, &request_id, outcome, now)
        }
        (Request::AskAutomation { .. }, Answer::Automation(answer)) => {
            s.data.mail.finish_automation(agent, ticket, Some(answer));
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

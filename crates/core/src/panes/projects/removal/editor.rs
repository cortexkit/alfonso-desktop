//! One opening of the review of a project's removal, from the services'
//! first reads to the person's choices. The value is made from the accepted
//! registration-only preview, the connection that serves the review and the
//! project's complete membership, and it lives exactly as long as the
//! dialog: closing the dialog drops it with every read and press it handed
//! out.
//!
//! Everything comes in as an explicit event and goes out as the draw model,
//! the queued reads and the answer to each press. Nothing here sends a
//! request, reads a clock or knows about windows: every time is passed in.
//!
//! A read or press counts only for the opening, connection, membership and
//! review revision it was made under. The revision moves on every change
//! that could make an earlier press or read mean something else, and it
//! never returns to an earlier number, so a choice changed and changed back
//! still refuses the reply or press made before the change.
//!
//! Once every service answered, checking chats on a computer asks Chat Views
//! to count those chats' records, one read per change on that computer.
//!
//! Whenever no count is outstanding, the choices as they stand go to the
//! registry as one combined preview, even with nothing checked. Remove is
//! offered only once that preview's reply matched: the removal is then
//! built at once, with a new request key, and waits for the person's press
//! (see `press`). Changing a choice gives up the preview or the unsent
//! removal and asks for a new preview.

use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
    sync::Arc,
};

use subc_client_rs::CallError;

use super::{agrees, named_consequences};
use crate::wire::projects::{
    Listing, Request,
    removal::{
        self, Plan, Registration,
        review::{GroupId, Owner},
        selection::{
            Problem, Query, Reading, Selection,
            confirmation::{self, Attempt, Pending},
            progress, records,
        },
    },
};

mod follow;
mod press;
mod roster;
mod sections;
mod stop;
pub use follow::{FILES_UNCHANGED, INTERVAL_MS, REGISTRATION_ONLY, Results};
pub use press::{CHECKING_CHANGES, Completed, Confirm, RETRY, SendTicket, UNKNOWN, Write};
pub use roster::{Computer, Link, Member, Roster};
pub use sections::{CHECKING_RECORDS, Choice, Control, Footer, Records, Row, Section};
pub use stop::Stop;

/// What one opening of the review is made from.
pub struct Opening {
    /// Tells this opening from every other the caller made.
    pub id: u64,
    /// The accepted registration-only preview of the project.
    pub plan: Plan,
    pub link: Link,
    /// The project's complete current membership with verified names, read
    /// by the caller independently of the preview's folder computers.
    pub roster: Roster,
    /// Makes a new request key each time it is called. The registry treats
    /// sends with the same key as one removal, so every removal built gets
    /// a key never used before; only Try removal again repeats one.
    pub keys: Box<dyn FnMut() -> String + Send>,
}

pub struct Editor {
    id: u64,
    plan: Plan,
    link: Link,
    roster: Arc<Roster>,
    computers: Vec<Computer>,
    keys: Box<dyn FnMut() -> String + Send>,
    revision: u64,
    covered: bool,
    /// The dialog's window is visible. Status reads go out only while it is.
    visible: bool,
    phase: Phase,
}

enum Phase {
    Reading {
        reading: Reading,
        slots: Vec<Slot>,
        /// Slots whose read is due to be handed out by [`Editor::reads`].
        queued: BTreeSet<usize>,
    },
    Review {
        choices: Choices,
        /// Chat Views reads by computer: at most one per computer, for the
        /// chats checked there now. While any is outstanding, no preview is
        /// asked for.
        counts: BTreeMap<String, Count>,
    },
    /// Remove was pressed. The removal may have happened from then on, so
    /// nothing can be chosen again in this opening.
    Sent(Box<press::Sent>),
    Stopped(Stop),
}

/// Where the person's choices are while the review is shown.
enum Choices {
    /// Chat Views is still counting the records of checked chats, so the
    /// choices can't be previewed yet.
    Counting(Selection),
    /// The combined preview of the choices shown.
    Previewing { pending: Pending, read: ReviewRead },
    /// The preview matched; the removal is built and waits for a press.
    Ready(Box<Attempt>),
}

impl Choices {
    fn selection(&self) -> &Selection {
        match self {
            Self::Counting(selection) => selection,
            Self::Previewing { pending, .. } => pending.selection(),
            Self::Ready(attempt) => attempt.selection(),
        }
    }

    /// Takes the choices back, giving up the preview or the unsent removal
    /// holding them. A removal waiting here was never sent, so it always
    /// gives them back.
    fn into_selection(self) -> Option<Selection> {
        match self {
            Self::Counting(selection) => Some(selection),
            Self::Previewing { pending, .. } => Some(pending.into_selection()),
            Self::Ready(attempt) => (*attempt).into_selection().ok(),
        }
    }
}

const PROVIDER_UNAVAILABLE: &str = "provider_unavailable";
const RECORD_RETRY_MS: u64 = 2_000;
const RECORD_WAIT_MS: u64 = 120_000;

/// A pending count or preview may be reading records the service hasn't
/// finished gathering. It keeps the original choices and gives every read
/// a new ticket, so a late reply cannot stand in for the new answer.
struct ReviewRead {
    deadline: u64,
    retry_at: Option<u64>,
    retried: bool,
    asked: Option<Arc<()>>,
}

impl ReviewRead {
    fn new(now_ms: u64) -> Self {
        Self {
            deadline: now_ms.saturating_add(RECORD_WAIT_MS),
            retry_at: None,
            retried: false,
            asked: None,
        }
    }

    fn hand_out(&mut self) -> Option<Arc<()>> {
        if self.asked.is_some() || self.retry_at.is_some() {
            return None;
        }
        let token = Arc::new(());
        self.asked = Some(token.clone());
        Some(token)
    }

    fn is_current(&self, token: &Arc<()>) -> bool {
        self.asked
            .as_ref()
            .is_some_and(|asked| Arc::ptr_eq(asked, token))
    }

    fn try_again(&mut self, result: &Result<Vec<u8>, CallError>, now_ms: u64) -> bool {
        if !matches!(result, Err(CallError::Module(error)) if error.code == PROVIDER_UNAVAILABLE)
            || now_ms >= self.deadline
        {
            return false;
        }
        self.asked = None;
        self.retried = true;
        self.retry_at = Some(now_ms.saturating_add(RECORD_RETRY_MS).min(self.deadline));
        true
    }

    fn next_ms(&self) -> Option<u64> {
        self.retry_at
            .or_else(|| self.retried.then_some(self.deadline))
    }

    fn timed_out(&self, now_ms: u64) -> bool {
        self.retried && now_ms >= self.deadline
    }

    fn tick(&mut self, now_ms: u64) {
        if self.retry_at.is_some_and(|at| now_ms >= at) {
            self.retry_at = None;
        }
    }
}

struct Count {
    query: Option<records::Query>,
    read: ReviewRead,
}

/// One of the initial reads. `query` is taken when its one answer is
/// accepted; `token` is replaced whenever the read is handed out again, so
/// only the newest ticket for the slot is answered.
struct Slot {
    query: Option<Query>,
    computer: String,
    failure: Option<ReadFailure>,
    token: Arc<()>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadFailure {
    Unanswered,
    Refused,
}

/// A read to send to `computer` over the review's link. Its answer comes
/// back with `ticket` through [`Editor::answer`].
pub struct Read {
    pub computer: String,
    pub request: Request,
    pub ticket: Ticket,
}

/// Identifies one handed-out read. It cannot be copied, so one read is
/// answered at most once.
pub struct Ticket {
    opening: u64,
    link: Link,
    roster: Arc<Roster>,
    revision: u64,
    kind: Kind,
    token: Arc<()>,
}

enum Kind {
    /// One of the initial reads, by its slot.
    Owner(usize),
    /// A Chat Views read, carrying the chats it counts.
    Records(records::Query),
    /// The combined preview, by the identity in [`Choices::Previewing`].
    Preview,
    /// A status read of a confirmed removal, carrying its query.
    Status(progress::Query),
}

/// What handing back a read's answer did.
#[derive(Debug, PartialEq, Eq)]
pub enum Answered {
    /// The read is not one this opening is waiting for now. Nothing changed.
    Stale,
    Accepted,
}

/// A press on one checkbox, carrying the opening and revision of the draw
/// it was made on and the control that draw showed.
pub struct Toggle {
    pub opening: u64,
    pub revision: u64,
    pub control: Control,
    pub checked: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Pressed {
    /// The choice changed, and with it the revision.
    Changed,
    /// The box already showed this choice. Nothing changed.
    Unchanged,
    Refused(Refusal),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The press was drawn for another opening or an earlier revision.
    Stale,
    /// Another dialog covers the review.
    Covered,
    /// There is no review to choose in: it is still being read, or stopped.
    NoReview,
    /// The review offers no such choice.
    NotOffered(Problem),
    /// There is nothing to confirm now: the preview is still being read, a
    /// send is on its way, or the outcome is known.
    NotReady,
    /// The app's input gate did not let the press through.
    Gate,
    /// The removal refused to send.
    Held(confirmation::Held),
}

/// Everything the dialog shows, for one moment.
#[derive(Debug, PartialEq, Eq)]
pub struct Draw {
    pub opening: u64,
    /// The revision every press made on this draw carries.
    pub revision: u64,
    /// The project's name.
    pub title: String,
    pub shown: Shown,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Shown {
    /// The services' reviews are still being read. Nothing can be chosen
    /// and nothing confirmed.
    Reading,
    Review {
        /// What removing the registration does, from the preview.
        registration: Vec<String>,
        /// The serving computer first, then the others by label.
        computers: Vec<Computer>,
        /// The shared records first, then each computer in the order of
        /// `computers`.
        sections: Vec<Section>,
        footer: Footer,
        confirmation: Confirmation,
    },
    /// The review ended without sending a removal.
    Stopped {
        text: String,
        offers_new_review: bool,
        blocked_id: Option<String>,
    },
    /// Remove was pressed and its answer hasn't come back.
    Sending,
    /// The removal may or may not have happened. The dialog offers Close,
    /// and `retry` as a second button only while the same removal may be
    /// sent again.
    Unknown {
        text: &'static str,
        retry: Option<&'static str>,
    },
    /// The registry refused the removal. Nothing is sent again.
    Refused { text: String, cannot_ask: bool },
    /// The registry removed the registration and named this removal, and
    /// each service's status reads tell what it did with the checked groups.
    Removed(Results),
}

/// What the review offers to confirm, under its choices.
#[derive(Debug, PartialEq, Eq)]
pub enum Confirmation {
    /// Chat Views is counting the records of checked chats. Nothing can be
    /// confirmed meanwhile.
    Counting,
    /// The registry is previewing the choices shown. Holds the line to show.
    Checking(&'static str),
    /// Remove may be pressed. `summary` is the registry's own description of
    /// the removal, which the serving computer shows when it asks the person
    /// to confirm on the device. The page doesn't repeat it, because its
    /// checked boxes already say the same.
    Ready { summary: String },
}

impl Editor {
    /// Starts the review, or stops it at once when the inputs can't be
    /// trusted. A valid opening queues both services' reads for every member.
    pub fn open(opening: Opening) -> Self {
        let Opening {
            id,
            plan,
            link,
            roster,
            keys,
        } = opening;
        let mut editor = Self {
            id,
            plan,
            link,
            roster: Arc::new(roster),
            computers: Vec::new(),
            keys,
            revision: 1,
            covered: false,
            visible: true,
            phase: Phase::Stopped(Stop::Changed),
        };
        editor.phase = editor.start();
        editor
    }

    fn start(&mut self) -> Phase {
        let Registration::Project { project, .. } = &self.plan.registration else {
            return Phase::Stopped(Stop::Changed);
        };
        self.computers = match self.roster.check(&self.plan, &self.link) {
            Ok(computers) => computers,
            Err(roster::Invalid::Membership) => return Phase::Stopped(Stop::Roster),
            Err(roster::Invalid::Names) => return Phase::Stopped(Stop::Names),
        };
        let ids: Vec<_> = self.computers.iter().map(|c| c.id.clone()).collect();
        match Reading::start(&project.project_id, &ids) {
            Ok((reading, queries)) => {
                let slots: Vec<_> = queries
                    .into_iter()
                    .map(|query| Slot {
                        computer: query.computer().to_owned(),
                        query: Some(query),
                        failure: None,
                        token: Arc::new(()),
                    })
                    .collect();
                Phase::Reading {
                    reading,
                    queued: (0..slots.len()).collect(),
                    slots,
                }
            }
            Err(problem) => Phase::Stopped(stop_for(problem)),
        }
    }

    pub fn opening(&self) -> u64 {
        self.id
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Hands out the reads due now, each once. A read handed out again after
    /// a change of revision replaces the earlier one.
    pub fn reads(&mut self) -> Vec<Read> {
        let ticket = |revision, kind, token| Ticket {
            opening: self.id,
            link: self.link.clone(),
            roster: self.roster.clone(),
            revision,
            kind,
            token,
        };
        match &mut self.phase {
            Phase::Reading { slots, queued, .. } => mem::take(queued)
                .into_iter()
                .filter_map(|slot| {
                    let entry = &mut slots[slot];
                    let query = entry.query.as_ref()?;
                    entry.token = Arc::new(());
                    Some(Read {
                        computer: entry.computer.clone(),
                        request: query.request(),
                        ticket: ticket(self.revision, Kind::Owner(slot), entry.token.clone()),
                    })
                })
                .collect(),
            Phase::Review { choices, counts } => {
                let mut reads = Vec::new();
                for (computer, count) in counts.iter_mut() {
                    let Some(token) = count.read.hand_out() else {
                        continue;
                    };
                    let query = count.query.take().expect("queued count has its query");
                    reads.push(Read {
                        computer: computer.clone(),
                        request: query.request(),
                        ticket: ticket(self.revision, Kind::Records(query), token),
                    });
                }
                if let Choices::Previewing { pending, read } = choices
                    && let Some(token) = read.hand_out()
                {
                    reads.push(Read {
                        computer: self.link.computer.clone(),
                        request: pending.request().clone(),
                        ticket: ticket(self.revision, Kind::Preview, token),
                    });
                }
                reads
            }
            Phase::Sent(sent) if self.visible && !self.covered => match sent.follow_mut() {
                Some(follow) => follow
                    .hand_out()
                    .into_iter()
                    .map(|(query, token)| Read {
                        computer: query.computer().to_owned(),
                        request: query.request(),
                        ticket: ticket(self.revision, Kind::Status(query), token),
                    })
                    .collect(),
                None => Vec::new(),
            },
            Phase::Sent(_) | Phase::Stopped(_) => Vec::new(),
        }
    }

    /// Hands back the answer to one read. The initial reads all get their
    /// turn to answer so the stop can name all affected computers. None of
    /// their failures says that there is nothing to delete.
    pub fn answer(
        &mut self,
        ticket: Ticket,
        result: Result<Vec<u8>, CallError>,
        now_ms: u64,
    ) -> Answered {
        if ticket.opening != self.id
            || ticket.link != self.link
            || !Arc::ptr_eq(&ticket.roster, &self.roster)
        {
            return Answered::Stale;
        }
        match ticket.kind {
            Kind::Owner(slot) if ticket.revision == self.revision => {
                self.answer_owner(slot, &ticket.token, result, now_ms)
            }
            Kind::Owner(_) => Answered::Stale,
            Kind::Records(query) => self.answer_records(query, &ticket.token, result, now_ms),
            Kind::Preview => self.answer_preview(&ticket.token, result, now_ms),
            Kind::Status(query) => self.answer_status(query, &ticket.token, result, now_ms),
        }
    }

    /// A status read is bound to its pair's current read, not to the
    /// revision, and taking its reply leaves the revision as it is: nothing
    /// the person could press depends on it.
    fn answer_status(
        &mut self,
        query: progress::Query,
        token: &Arc<()>,
        result: Result<Vec<u8>, CallError>,
        now_ms: u64,
    ) -> Answered {
        let Phase::Sent(sent) = &mut self.phase else {
            return Answered::Stale;
        };
        match sent.follow_mut() {
            Some(follow) => {
                if follow.answer(query, token, result, now_ms) {
                    Answered::Accepted
                } else {
                    Answered::Stale
                }
            }
            None => Answered::Stale,
        }
    }

    fn answer_owner(
        &mut self,
        slot: usize,
        token: &Arc<()>,
        result: Result<Vec<u8>, CallError>,
        now_ms: u64,
    ) -> Answered {
        let Phase::Reading { reading, slots, .. } = &mut self.phase else {
            return Answered::Stale;
        };
        let Some(slot) = slots
            .get_mut(slot)
            .filter(|slot| Arc::ptr_eq(&slot.token, token))
        else {
            return Answered::Stale;
        };
        let Some(query) = slot.query.take() else {
            return Answered::Stale;
        };
        slot.failure = match result {
            Ok(bytes) => reading
                .accept(query, &bytes)
                .err()
                .map(|_| ReadFailure::Refused),
            Err(CallError::Module(_)) => Some(ReadFailure::Refused),
            Err(_) => Some(ReadFailure::Unanswered),
        };
        if slots.iter().all(|slot| slot.query.is_none()) {
            let roster = &self.roster;
            let failures = |failure| {
                self.computers
                    .iter()
                    .filter(|c| {
                        slots
                            .iter()
                            .any(|slot| slot.computer == c.id && slot.failure == Some(failure))
                    })
                    .filter_map(|c| member_name(roster, &c.id))
                    .collect::<Vec<_>>()
            };
            let unanswered = failures(ReadFailure::Unanswered);
            let refused = failures(ReadFailure::Refused);
            if !unanswered.is_empty() {
                self.stop(Stop::Unanswered(unanswered));
            } else if !refused.is_empty() {
                self.stop(Stop::ServiceRefused(refused));
            } else {
                self.finish(now_ms);
            }
        }
        Answered::Accepted
    }

    /// A Chat Views read is bound to the chats checked on its computer, not
    /// to the revision: a change on another computer moves the revision but
    /// must leave this computer's count standing, and any change of this
    /// computer's chats replaces the read and retires its ticket.
    fn answer_records(
        &mut self,
        query: records::Query,
        token: &Arc<()>,
        result: Result<Vec<u8>, CallError>,
        now_ms: u64,
    ) -> Answered {
        let name = member_name(&self.roster, query.computer());
        let Phase::Review {
            choices: Choices::Counting(selection),
            counts,
        } = &mut self.phase
        else {
            return Answered::Stale;
        };
        let Some(count) = counts
            .get_mut(query.computer())
            .filter(|count| count.read.is_current(token))
        else {
            return Answered::Stale;
        };
        if count.read.timed_out(now_ms) {
            self.stop(named_stop(name, Stop::ServiceRefused));
            return Answered::Accepted;
        }
        if count.read.try_again(&result, now_ms) {
            count.query = Some(query);
            return Answered::Accepted;
        }
        counts.remove(query.computer());
        let accepted = match result {
            Ok(bytes) => match selection.accept_records(query, &bytes, now_ms) {
                // The chats it counted are no longer the ones checked.
                Err(Problem::DifferentOpening) => {
                    self.preview_due(now_ms);
                    return Answered::Stale;
                }
                Err(Problem::Unreadable(_)) => Err(named_stop(name, Stop::ServiceRefused)),
                other => other.map_err(stop_for),
            },
            Err(CallError::Module(_)) => Err(named_stop(name, Stop::ServiceRefused)),
            Err(_) => Err(named_stop(name, Stop::Unanswered)),
        };
        match accepted {
            Ok(()) => {
                self.advance();
                self.preview_due(now_ms);
            }
            Err(stop) => self.stop(stop),
        }
        Answered::Accepted
    }

    /// The combined preview is bound to the choices it was asked for, not
    /// to the revision: any change of choice gives it up and asks again, so
    /// a covering dialog, which changes no choice, leaves it standing. A
    /// reply to a preview given up is dropped here, before it is read.
    ///
    /// A reply that doesn't match its request stops the review. A new review
    /// never carries the choices or the preview that failed here.
    fn answer_preview(
        &mut self,
        token: &Arc<()>,
        result: Result<Vec<u8>, CallError>,
        now_ms: u64,
    ) -> Answered {
        let Phase::Review {
            choices: Choices::Previewing { read, .. },
            ..
        } = &mut self.phase
        else {
            return Answered::Stale;
        };
        if !read.is_current(token) {
            return Answered::Stale;
        }
        if read.timed_out(now_ms) {
            self.stop(Stop::Refused(PROVIDER_UNAVAILABLE.into()));
            return Answered::Accepted;
        }
        if read.try_again(&result, now_ms) {
            return Answered::Accepted;
        }
        let Phase::Review {
            choices: Choices::Previewing { pending, .. },
            counts,
        } = mem::replace(&mut self.phase, Phase::Stopped(Stop::Incomplete))
        else {
            unreachable!("checked above");
        };
        self.revision += 1;
        let built = match pending.accept(&self.plan, result, now_ms) {
            Ok(reviewed) => {
                let key = (self.keys)();
                reviewed
                    .into_attempt(&self.link.computer, self.id, &key, now_ms)
                    .map_err(stop_for)
            }
            Err(failure) => Err(self.preview_stop(failure)),
        };
        self.phase = match built {
            Ok(attempt) => Phase::Review {
                choices: Choices::Ready(Box::new(attempt)),
                counts,
            },
            Err(stop) => Phase::Stopped(stop),
        };
        Answered::Accepted
    }

    /// Only the registry's own refusals use its wording; a reply that can't
    /// be read or doesn't match is an incomplete review.
    fn preview_stop(&self, failure: confirmation::Failure) -> Stop {
        match failure {
            confirmation::Failure::Expired => Stop::Expired,
            confirmation::Failure::WrongRegistration => Stop::Changed,
            confirmation::Failure::Reply(removal::Failure::Unreadable) => {
                self.preview_computer_stop(Stop::ServiceRefused)
            }
            confirmation::Failure::Reply(removal::Failure::NoAnswer) => {
                self.preview_computer_stop(Stop::Unanswered)
            }
            confirmation::Failure::Reply(removal::Failure::InUse(ids)) => Stop::Blocked {
                name: None,
                id: match ids.as_slice() {
                    [id] => Some(id.clone()),
                    _ => None,
                },
            },
            confirmation::Failure::Reply(removal::Failure::CannotAsk) => {
                Stop::Refused(crate::wire::projects::PRESENCE_UNAVAILABLE.into())
            }
            confirmation::Failure::Reply(removal::Failure::Refused(code)) => Stop::Refused(code),
        }
    }

    fn preview_computer_stop(&self, stop: fn(Vec<String>) -> Stop) -> Stop {
        named_stop(member_name(&self.roster, &self.link.computer), stop)
    }

    /// Asks for the combined preview of the choices as they stand, unless
    /// Chat Views is still counting or a preview or removal already holds
    /// them.
    fn preview_due(&mut self, now_ms: u64) {
        if !matches!(&self.phase, Phase::Review {
            choices: Choices::Counting(_),
            counts,
        } if counts.is_empty())
        {
            return;
        }
        let Phase::Review {
            choices: Choices::Counting(selection),
            counts,
        } = mem::replace(&mut self.phase, Phase::Stopped(Stop::Incomplete))
        else {
            unreachable!("checked above");
        };
        match selection.into_preview(now_ms) {
            Ok(pending) => {
                self.phase = Phase::Review {
                    choices: Choices::Previewing {
                        pending,
                        read: ReviewRead::new(now_ms),
                    },
                    counts,
                }
            }
            Err(problem) => {
                self.revision += 1;
                self.phase = Phase::Stopped(stop_for(problem));
            }
        }
    }

    /// Takes the choices back into [`Choices::Counting`] so they can be
    /// changed, giving up any preview or unsent removal holding them.
    /// Returns false when there is no review to change.
    fn reclaim(&mut self) -> bool {
        match mem::replace(&mut self.phase, Phase::Stopped(Stop::Incomplete)) {
            Phase::Review { choices, counts } => match choices.into_selection() {
                Some(selection) => {
                    self.phase = Phase::Review {
                        choices: Choices::Counting(selection),
                        counts,
                    };
                    true
                }
                None => {
                    self.revision += 1;
                    false
                }
            },
            other => {
                self.phase = other;
                false
            }
        }
    }

    fn finish(&mut self, now_ms: u64) {
        let Phase::Reading { reading, .. } =
            mem::replace(&mut self.phase, Phase::Stopped(Stop::Incomplete))
        else {
            return;
        };
        self.phase = match reading.finish(now_ms) {
            Ok(selection) => Phase::Review {
                choices: Choices::Counting(selection),
                counts: BTreeMap::new(),
            },
            Err(problem) => Phase::Stopped(stop_for(problem)),
        };
        self.preview_due(now_ms);
    }

    /// Ends the review before anything was sent. The first stop stands, and
    /// a removal already sent is never undone by a stop.
    fn stop(&mut self, stop: Stop) {
        if matches!(self.phase, Phase::Reading { .. } | Phase::Review { .. }) {
            self.revision += 1;
            self.phase = Phase::Stopped(stop);
        }
    }

    /// Moves the revision on. Initial reads still outstanding are handed
    /// out again under the new revision, and their earlier tickets go stale.
    fn advance(&mut self) {
        self.revision += 1;
        if let Phase::Reading { slots, queued, .. } = &mut self.phase {
            for (index, slot) in slots.iter_mut().enumerate() {
                if slot.query.is_some() {
                    slot.token = Arc::new(());
                    queued.insert(index);
                }
            }
        }
    }

    /// Ages the review and releases delayed reads. After removal, status
    /// reads whose turn came are queued while the results are shown.
    pub fn tick(&mut self, now_ms: u64) {
        let shown = self.shown();
        if let Phase::Sent(sent) = &mut self.phase {
            sent.tick(now_ms, shown);
        }
        if self.expired(now_ms) {
            self.stop(Stop::Expired);
        } else if let Phase::Review { choices, counts } = &mut self.phase {
            if let Some((computer, _)) = counts
                .iter()
                .find(|(_, count)| count.read.timed_out(now_ms))
            {
                let name = member_name(&self.roster, computer);
                self.stop(named_stop(name, Stop::ServiceRefused));
                return;
            }
            for count in counts.values_mut() {
                count.read.tick(now_ms);
            }
            if let Choices::Previewing { read, .. } = choices {
                if read.timed_out(now_ms) {
                    self.stop(Stop::Refused(PROVIDER_UNAVAILABLE.into()));
                } else {
                    read.tick(now_ms);
                }
            }
        }
    }

    /// Nothing covers the dialog and its window is visible.
    fn shown(&self) -> bool {
        self.visible && !self.covered
    }

    /// When the caller should next call [`Editor::tick`] for a delayed
    /// review read or a status read while the results are shown.
    pub fn next_read_ms(&self) -> Option<u64> {
        match &self.phase {
            Phase::Sent(sent) if self.shown() => sent.follow().and_then(|f| f.next_due()),
            Phase::Review {
                choices: Choices::Previewing { read, .. },
                ..
            } => read.next_ms(),
            Phase::Review { counts, .. } => counts
                .values()
                .filter_map(|count| count.read.next_ms())
                .min(),
            _ => None,
        }
    }

    fn expired(&self, now_ms: u64) -> bool {
        // The selection checks every review it holds, Chat Views' counts
        // included, before it counts the chats checked on a computer.
        matches!(&self.phase, Phase::Review { choices, .. }
            if choices.selection().selected_chat_count(&self.link.computer, now_ms)
                == Err(Problem::Expired))
    }

    /// The app's connection to the serving computer now is `link`. Any
    /// other computer or epoch than the review's ends the review. After
    /// Remove was pressed it ends no review: an answer still on its way
    /// over the old connection is no longer taken, so the outcome stays
    /// unknown, and the removal is never sent again over another one. Once
    /// the removal is confirmed, it stops every status read still needed.
    pub fn link(&mut self, link: Link) {
        if link == self.link {
            return;
        }
        self.link = link;
        if let Phase::Sent(sent) = &mut self.phase {
            sent.link_lost = true;
            sent.abandon();
            self.revision += 1;
        } else {
            self.stop(Stop::Roster);
        }
    }

    /// The project's membership as last read. Any change of member, name or
    /// link ends the review; the same members in another order change
    /// nothing. After Remove was pressed, a change leaves the outcome as it
    /// is but closes Try removal again: the membership the removal was
    /// reviewed for is gone. Once the removal is confirmed, it stops every
    /// status read still needed.
    pub fn roster(&mut self, roster: Roster) {
        if self.roster.same(&roster) {
            return;
        }
        self.roster = Arc::new(roster);
        if let Phase::Sent(sent) = &mut self.phase {
            sent.roster_changed = true;
            sent.abandon();
            self.revision += 1;
        } else {
            self.stop(Stop::Roster);
        }
    }

    /// The serving computer's registry as last read. A listing that no
    /// longer describes the registration the person saw ends the review. A
    /// listing missing its project or workspace list was not read, and says
    /// nothing either way. Once Remove was pressed the listing says nothing
    /// about the removal's outcome, which only its answer tells: the
    /// registration may be gone because of it, or for another reason.
    pub fn registry(&mut self, list: &Listing) {
        if matches!(self.phase, Phase::Sent(_)) {
            return;
        }
        if list.projects.is_some() && list.workspaces.is_some() && !agrees(&self.plan, list) {
            self.stop(Stop::Changed);
        }
    }

    /// Another dialog opened over the review. Presses made before it opened
    /// no longer count, and none count while it stays. No status read goes
    /// out while it stays, and the reply to one already out changes nothing.
    pub fn cover(&mut self) {
        if !self.covered {
            self.covered = true;
            self.advance();
            if let Phase::Sent(sent) = &mut self.phase {
                sent.pause();
            }
        }
    }

    pub fn uncover(&mut self) {
        self.covered = false;
        self.resume();
    }

    /// Whether the dialog's window can be seen. While it can't, status reads
    /// stop as they do under a covering dialog.
    pub fn visible(&mut self, visible: bool) {
        if visible == self.visible {
            return;
        }
        self.visible = visible;
        if !visible && let Phase::Sent(sent) = &mut self.phase {
            sent.pause();
        }
        self.resume();
    }

    /// Queues the status reads whose turn came, if the results are shown.
    fn resume(&mut self) {
        let shown = self.shown();
        if shown && let Phase::Sent(sent) = &mut self.phase {
            sent.resume();
        }
    }

    /// Whether `group` on `computer` is checked now.
    pub fn checked(&self, computer: &str, group: GroupId) -> bool {
        matches!(&self.phase, Phase::Review { choices, .. }
            if choices.selection().checked(computer, group))
    }

    /// Applies a press on a checkbox the current draw shows. Changing the
    /// chats checked on a computer drops that computer's Chat Views counts
    /// and both choices drawn from them, and queues one read for the chats
    /// checked now; no other computer is touched. Any change gives up the
    /// preview or the unsent removal made from the earlier choices.
    pub fn toggle(&mut self, press: Toggle, now_ms: u64) -> Pressed {
        if press.opening != self.id || press.revision != self.revision {
            return Pressed::Refused(Refusal::Stale);
        }
        if self.covered {
            return Pressed::Refused(Refusal::Covered);
        }
        self.tick(now_ms);
        let Phase::Review { choices, .. } = &self.phase else {
            return Pressed::Refused(Refusal::NoReview);
        };
        let selection = choices.selection();
        let shown = match sections::sections(selection, &self.computers, now_ms) {
            Ok(shown) => shown,
            Err(problem) => return Pressed::Refused(Refusal::NotOffered(problem)),
        };
        if !sections::offered(&shown, &press.control) {
            let problem = sections::refusal(selection, &press.control);
            return Pressed::Refused(Refusal::NotOffered(problem));
        }
        let checked = press.checked;
        let halves = [GroupId::MemoriesShared, GroupId::AnswersShared];
        let unchanged = match &press.control {
            Control::Group { computer, group } => selection.checked(computer, *group) == checked,
            Control::Shared => {
                let issuer = &selection.shared_with()[0];
                halves
                    .iter()
                    .all(|&g| selection.checked(issuer, g) == checked)
            }
            Control::Records { review, group } => {
                selection.checked(review.computer(), *group) == checked
            }
        };
        if unchanged {
            return Pressed::Unchanged;
        }
        if !self.reclaim() {
            return Pressed::Refused(Refusal::NoReview);
        }
        let Phase::Review {
            choices: Choices::Counting(selection),
            ..
        } = &mut self.phase
        else {
            unreachable!("reclaimed above");
        };
        let applied = match &press.control {
            Control::Group { computer, group } => selection.set(computer, *group, checked),
            Control::Shared => {
                let issuer = selection.shared_with()[0].clone();
                halves
                    .into_iter()
                    .try_for_each(|g| selection.set(&issuer, g, checked))
            }
            Control::Records { review, group } => {
                selection.set_record(review, *group, checked, now_ms)
            }
        };
        // The earlier preview or removal is given up either way, so the
        // revision moves and the choices are previewed again.
        self.advance();
        if let Control::Group { computer, group } = &press.control
            && group.owner() == Owner::AgentCoordination
        {
            self.recount(computer, now_ms);
        }
        self.preview_due(now_ms);
        match applied {
            Ok(()) => Pressed::Changed,
            Err(problem) => Pressed::Refused(Refusal::NotOffered(problem)),
        }
    }

    /// Replaces `computer`'s Chat Views read with one for the chats checked
    /// there now, or drops it when none are.
    fn recount(&mut self, computer: &str, now_ms: u64) {
        let Phase::Review {
            choices: Choices::Counting(selection),
            counts,
        } = &mut self.phase
        else {
            return;
        };
        match selection.begin_records(computer, now_ms) {
            Ok(Some(query)) => {
                counts.insert(
                    computer.to_owned(),
                    Count {
                        query: Some(query),
                        read: ReviewRead::new(now_ms),
                    },
                );
            }
            Ok(None) => {
                counts.remove(computer);
            }
            Err(problem) => self.stop(stop_for(problem)),
        }
    }

    pub fn draw(&self, now_ms: u64) -> Draw {
        let title = match &self.plan.registration {
            Registration::Project { project, .. } => project.name.clone(),
            Registration::Workspace { workspace, .. } => workspace.name.clone(),
        };
        let shown = match &self.phase {
            _ if self.expired(now_ms) => Shown::Stopped {
                text: Stop::Expired.text(),
                offers_new_review: false,
                blocked_id: None,
            },
            Phase::Reading { .. } => Shown::Reading,
            Phase::Review { choices, .. } => {
                let selection = choices.selection();
                match sections::sections(selection, &self.computers, now_ms) {
                    Ok(sections) => {
                        let confirmation = match choices {
                            Choices::Counting(_) => Confirmation::Counting,
                            Choices::Previewing { read, .. } => {
                                Confirmation::Checking(if read.retried {
                                    sections::CHECKING_RECORDS
                                } else {
                                    CHECKING_CHANGES
                                })
                            }
                            Choices::Ready(attempt) => Confirmation::Ready {
                                summary: attempt.summary().to_owned(),
                            },
                        };
                        let mut footer = sections::footer(selection, &self.computers);
                        footer.enabled = matches!(confirmation, Confirmation::Ready { .. });
                        let computers: Vec<_> =
                            self.computers.iter().map(|pc| pc.name.as_str()).collect();
                        Shown::Review {
                            registration: named_consequences(&self.plan, &computers),
                            computers: self.computers.clone(),
                            sections,
                            footer,
                            confirmation,
                        }
                    }
                    Err(problem) => stopped(&stop_for(problem)),
                }
            }
            Phase::Sent(sent) => sent.shown(now_ms, &title, &self.computers),
            Phase::Stopped(stop) => stopped(stop),
        };
        Draw {
            opening: self.id,
            revision: self.revision,
            title,
            shown,
        }
    }
}

fn stopped(stop: &Stop) -> Shown {
    Shown::Stopped {
        text: stop.text(),
        offers_new_review: stop.offers_new_review(),
        blocked_id: match stop {
            Stop::Blocked { id, .. } => id.clone(),
            _ => None,
        },
    }
}

fn named_stop(name: Option<String>, stop: fn(Vec<String>) -> Stop) -> Stop {
    name.map_or(Stop::Roster, |name| stop(vec![name]))
}

fn member_name(roster: &Roster, computer: &str) -> Option<String> {
    roster
        .members
        .iter()
        .find(|member| member.id == computer)?
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

fn stop_for(problem: Problem) -> Stop {
    match problem {
        Problem::InvalidRoster => Stop::Roster,
        Problem::Expired => Stop::Expired,
        _ => Stop::Incomplete,
    }
}

#[cfg(test)]
mod tests;

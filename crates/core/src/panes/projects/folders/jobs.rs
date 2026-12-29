//! Folder jobs from the press that sends `project.folder_add` to the job's
//! end. The [`Owner`] holds them in memory for the app session, apart from
//! any form or window: closing a form, a window or the Projects page never cancels
//! a job, and the existing Add project and command entries open the job or
//! unanswered Add held for that workspace and computer ([`Owner::view`])
//! instead of a new form.
//!
//! An Add whose answer never came, or couldn't be read, is never sent as a
//! second job: the owner keeps it with its key, and Try again sends that
//! very request again, only for the same person and computer. A job is
//! known by the person who started it, its computer with the pairing it was
//! reviewed on, and its id ([`JobRef`]). While someone else is signed in it
//! is parked: nothing is read, cancelled or opened for it.
//!
//! A job is followed through its computer's `project.folder_jobs_watch`,
//! opened with `{}` before its first status read. Each job is read by its
//! exact id when it starts, on every notice and every time the watch opens
//! again, notices that arrive while a read is out making one more read. A
//! watch that ends opens again after [`REOPEN_AFTER`], or after an error
//! after twice its last wait, up to a minute; a notice starts the wait over.
//! A read that fails keeps the progress shown and waits the same way before
//! that one read goes again. Once a job ends nothing more is read for it,
//! but for the one read of the project list that finds the project it
//! added. Nothing here sends a start or a cancel again on its own.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fmt,
    ops::RangeInclusive,
    time::{Duration, Instant},
};

use super::{NewSource, cooldown::Cooldowns, draft::Refusal};
use crate::wire::{
    REOPEN_AFTER,
    projects::{
        Listing, Request,
        folder_jobs::{
            self, AddRefusal, AddRequest, Answer, CancelRefusal, FailReason, JobState, JobStatus,
            Lost, Started,
        },
    },
};

/// The longest wait before a watch opens again or a failed read goes again.
const LONGEST_WAIT: Duration = Duration::from_secs(60);
// Stop asking after three answers we can't read, so a failed read can't hold Add indefinitely.
const UNREADABLE_ATTEMPTS: u8 = 3;

/// The lengths, in bytes, a request key may have.
const KEY_BYTES: RangeInclusive<usize> = 1..=512;

/// The computer a job runs on: its machine id, and for a paired computer
/// the pairing the form was reviewed on.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Computer {
    pub machine: String,
    pub pairing: Option<String>,
}

/// One reviewed Add: who pressed it, where, what, and the key it goes
/// with. Its request is built once, so Try again sends the very same one.
#[derive(Clone, PartialEq, Eq)]
pub struct Attempt {
    principal: String,
    computer: Computer,
    workspace_id: String,
    name: String,
    source: NewSource,
    key: String,
    request: AddRequest,
}

impl Attempt {
    /// The Add of the folder `name` from `source` in the workspace
    /// `workspace_id` on `computer`, pressed by `principal` with the fresh
    /// key `key`. No domain is sent: the person chooses the project's kind
    /// once it is added. `None` for a key outside 1 to 512 bytes, a name
    /// the folder rules refuse, or no person or workspace.
    pub fn new(
        principal: &str,
        computer: Computer,
        workspace_id: &str,
        name: &str,
        source: NewSource,
        key: &str,
    ) -> Option<Self> {
        if !KEY_BYTES.contains(&key.len())
            || principal.is_empty()
            || workspace_id.is_empty()
            || super::name::check(name).is_err()
        {
            return None;
        }
        let request = folder_jobs::folder_add(workspace_id, name, source.wire(), key);
        Some(Self {
            principal: principal.to_owned(),
            computer,
            workspace_id: workspace_id.to_owned(),
            name: name.to_owned(),
            source,
            key: key.to_owned(),
            request,
        })
    }

    pub fn principal(&self) -> &str {
        &self.principal
    }

    pub fn computer(&self) -> &Computer {
        &self.computer
    }

    pub fn workspace_id(&self) -> &str {
        &self.workspace_id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn source(&self) -> &NewSource {
        &self.source
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn request(&self) -> &AddRequest {
        &self.request
    }
}

// The request holds a public address, which is never printed for a log.
impl fmt::Debug for Attempt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Attempt")
            .field("computer", &self.computer)
            .field("workspace_id", &self.workspace_id)
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

/// A job, as the person who started it, its computer and its id name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobRef {
    pub principal: String,
    pub computer: Computer,
    pub job_id: String,
}

/// Why an Add can't go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    /// The workspace on that computer has a live job or an unanswered Add,
    /// which shows instead.
    Held,
    /// The key went with a request before.
    KeyUsed,
}

/// What an Add's answer leaves the form with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answered {
    /// The job started: its progress shows, and the Add is never sent again.
    Started,
    /// Refused, with nothing started. A new Add takes a new key.
    Refused(Refusal),
    /// No answer that says whether a job started: "We haven't heard back
    /// yet." with Try again.
    Unresolved,
    /// The request never left this computer: nothing happened.
    NotSent,
    /// Not an answer to an Add held, or a success came first: dropped.
    Ignored,
}

/// Where a job's cancel stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cancel {
    None,
    /// Sent, and the job hasn't ended: "Waiting for cancellation…".
    Pending,
    /// The cancel's answer was lost: "Couldn't confirm cancellation." with
    /// Check again, which reads the status only. `confirmed` once a status
    /// read sent after the loss shows the job can still be cancelled, so
    /// Cancel works again.
    Unconfirmed {
        confirmed: bool,
    },
}

/// The one read of the project list after a job is done.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Readback {
    NotYet,
    Owed,
    Out(u64),
    Found(String),
    Failed,
}

#[derive(Clone, Debug)]
struct Job {
    id: String,
    status: Option<JobStatus>,
    /// A status read is owed: at the start, on a notice, on the watch
    /// opening again, or after a failed read's wait.
    owed: bool,
    /// The number of the status read out, when one is. Reads are numbered
    /// in the order they go.
    out: Option<u64>,
    /// How many status reads went.
    reads: u64,
    /// After a cancel whose answer was lost, or that the computer refused
    /// as not cancellable: the number of the last read that went before
    /// that answer. Cancel stays off until a read numbered after it
    /// answers, so a status asked for before the cancel never says the job
    /// can be cancelled again.
    fresh_after: Option<u64>,
    wait: Duration,
    not_before: Option<Instant>,
    progress_failed: bool,
    unreadable: u8,
    rechecking_unreadable: bool,
    cancel: Cancel,
    readback: Readback,
}

impl Job {
    fn new(id: String) -> Self {
        Self {
            id,
            status: None,
            owed: true,
            out: None,
            reads: 0,
            fresh_after: None,
            wait: Duration::ZERO,
            not_before: None,
            progress_failed: false,
            unreadable: 0,
            rechecking_unreadable: false,
            cancel: Cancel::None,
            readback: Readback::NotYet,
        }
    }

    fn ended(&self) -> bool {
        self.unreadable == UNREADABLE_ATTEMPTS
            || self
                .status
                .as_ref()
                .is_some_and(|status| status.state.ended())
    }

    fn owe(&mut self) {
        if !self.ended() {
            self.owed = true;
        }
    }

    /// Cancel waits for a status read that goes after now, and one is owed.
    fn await_fresh(&mut self) {
        self.fresh_after = Some(self.reads);
        self.owe();
    }

    /// Whether Cancel clone may be held now: the last status says the job
    /// can be cancelled, no cancel is waiting or unconfirmed, and no fresh
    /// status is awaited.
    fn can_cancel(&self) -> bool {
        !self.ended()
            && self.fresh_after.is_none()
            && matches!(
                self.cancel,
                Cancel::None | Cancel::Unconfirmed { confirmed: true }
            )
            && self
                .status
                .as_ref()
                .is_some_and(|status| cancellable(&status.state))
    }

    /// A status of this job, read or answered to a cancel. `fresh` when it
    /// was asked for after the last lost or refused cancel. An older status
    /// still counts for an end or for registering, which are true whenever
    /// they were read, but never says the job can be cancelled again. Once
    /// the job ended, nothing replaces its end.
    fn take(&mut self, status: JobStatus, fresh: bool) {
        if self.ended() || status.job_id != self.id {
            return;
        }
        self.unreadable = 0;
        let state = &status.state;
        if fresh || state.ended() {
            self.fresh_after = None;
        }
        self.cancel = match self.cancel {
            _ if state.ended() => Cancel::None,
            // A job registering its project can no longer be cancelled, so
            // there is nothing left to wait for or confirm.
            _ if !cancellable(state) => Cancel::None,
            Cancel::Unconfirmed { .. } if fresh => Cancel::Unconfirmed { confirmed: true },
            cancel => cancel,
        };
        if state.ended() {
            self.owed = false;
        }
        if matches!(state, JobState::Done(_)) {
            self.readback = Readback::Owed;
        }
        self.status = Some(status);
    }
}

/// Whether a job in `state` takes a cancel.
pub fn cancellable(state: &JobState) -> bool {
    matches!(
        state,
        JobState::Preparing | JobState::Cloning | JobState::CheckingOut
    )
}

#[derive(Clone, Debug)]
enum Stage {
    /// The Add went; no answer yet.
    Sending,
    /// No answer said whether a job started.
    Unresolved,
    /// Try again went; no answer yet.
    Retrying,
    /// Boxed: a job holds far more than the stages before it.
    Job(Box<Job>),
}

#[derive(Clone, Debug)]
struct Entry {
    attempt: Attempt,
    stage: Stage,
}

impl Entry {
    /// A job that hasn't ended, or an Add not known to have started one.
    fn live(&self) -> bool {
        match &self.stage {
            Stage::Job(job) => !job.ended(),
            _ => true,
        }
    }

    fn job_ref(&self) -> Option<JobRef> {
        let Stage::Job(job) = &self.stage else {
            return None;
        };
        Some(JobRef {
            principal: self.attempt.principal.clone(),
            computer: self.attempt.computer.clone(),
            job_id: job.id.clone(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WatchState {
    /// To be opened.
    Closed,
    Opening,
    Open,
    /// Ended; opens again at this time.
    Waiting(Instant),
}

#[derive(Clone, Copy, Debug)]
struct Watch {
    state: WatchState,
    wait: Duration,
}

/// What the app sends next, each once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Demand {
    /// Open `project.folder_jobs_watch` with `{}` on this computer.
    Watch(Computer),
    /// Read the job's status by its id.
    Read(JobRef),
    /// Refresh the job's computer's project list and placement once, as
    /// read `read`, for [`Owner::readback`].
    Readback { job: JobRef, read: u64 },
}

/// What a job or unanswered Add shows.
#[derive(Clone, Copy, Debug)]
pub enum Shown<'a> {
    /// The Add went; no answer yet.
    Sending,
    /// "We haven't heard back yet." with Try again, which is off while
    /// `retrying`.
    Unresolved {
        retrying: bool,
    },
    Job(JobView<'a>),
}

/// A started job, as its progress shows it.
#[derive(Clone, Copy, Debug)]
pub struct JobView<'a> {
    pub id: &'a str,
    /// The last status read; none before the first.
    pub status: Option<&'a JobStatus>,
    /// The last status read failed: "Couldn't update progress.".
    pub progress_failed: bool,
    pub unreadable: bool,
    pub cancel: Cancel,
    /// Whether Cancel clone may be held now: the last status says the job
    /// can be cancelled, no cancel is waiting or unconfirmed, and after a
    /// cancel that was lost or refused as not cancellable, a status read
    /// sent since has answered. Whether the computer still offers the
    /// cancel is the app's to add.
    pub can_cancel: bool,
    /// The project the job added, once the refreshed list shows it in the
    /// same workspace on the same computer: View project turns on.
    pub project: Option<&'a str>,
    /// The refreshed list didn't show it: "The project was added, but the
    /// list couldn't be updated." with Check again.
    pub list_failed: bool,
}

/// A job or unanswered Add with what it shows.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    pub attempt: &'a Attempt,
    pub shown: Shown<'a>,
}

/// A clone wait keeps the original delay for the form's notice, not a countdown.
#[derive(Clone, Copy)]
pub struct ClonePause {
    pub until: Instant,
    pub delay: Duration,
}

/// Every folder job and unanswered Add of this app session.
#[derive(Default)]
pub struct Owner {
    entries: Vec<Entry>,
    /// Every key sent, so a different request never takes one again.
    keys: HashSet<String>,
    /// Keys the computer took for another request: never sent again.
    disallowed: HashSet<String>,
    watches: BTreeMap<Computer, Watch>,
    readbacks: u64,
    /// Waits on reads of GitHub accounts and repositories.
    pub cooldowns: Cooldowns,
    /// Waits on new clones, by the person using this app and GitHub installation.
    /// Neither the source repository nor the destination computer changes the wait.
    clone_pauses: BTreeMap<String, BTreeMap<u64, ClonePause>>,
}

impl Owner {
    pub fn clone_pause(
        &self,
        principal: &str,
        installation: u64,
        now: Instant,
    ) -> Option<ClonePause> {
        self.clone_pauses
            .get(principal)?
            .get(&installation)
            .copied()
            .filter(|pause| pause.until > now)
    }

    /// Only a newly accepted terminal status can pause clones. Use the job's
    /// start, not a selection that may have changed since that start.
    fn pause_clones(&mut self, job: &JobRef, now: Instant) {
        let Some(entry) = self.entry_of(job) else {
            return;
        };
        let Stage::Job(held) = &entry.stage else {
            return;
        };
        let Some(JobState::Failed(FailReason::RateLimited {
            retry_after: Some(delay),
        })) = held.status.as_ref().map(|status| &status.state)
        else {
            return;
        };
        let (Some(installation), Some(until)) = (
            entry.attempt.source().installation(),
            now.checked_add(*delay),
        ) else {
            return;
        };
        let delay = *delay;
        if delay.is_zero() {
            return;
        }
        let pauses = self.clone_pauses.entry(job.principal.clone()).or_default();
        let pause = pauses
            .entry(installation)
            .or_insert(ClonePause { until, delay });
        if pause.until < until {
            *pause = ClonePause { until, delay };
        }
    }

    fn at(&self, machine: &str, workspace_id: &str) -> Option<usize> {
        self.entries.iter().position(|entry| {
            entry.attempt.computer.machine == machine && entry.attempt.workspace_id == workspace_id
        })
    }

    /// The job or unanswered Add held for the workspace `workspace_id` on
    /// the computer `machine`, when `principal` started it. The Add project
    /// and command entries show it instead of a new form.
    pub fn view(&self, principal: &str, machine: &str, workspace_id: &str) -> Option<View<'_>> {
        let entry = &self.entries[self.at(machine, workspace_id)?];
        if entry.attempt.principal != principal {
            return None;
        }
        let shown = match &entry.stage {
            Stage::Sending => Shown::Sending,
            Stage::Unresolved => Shown::Unresolved { retrying: false },
            Stage::Retrying => Shown::Unresolved { retrying: true },
            Stage::Job(job) => Shown::Job(JobView {
                id: &job.id,
                status: job.status.as_ref(),
                progress_failed: job.progress_failed,
                unreadable: job.unreadable == UNREADABLE_ATTEMPTS,
                cancel: job.cancel,
                can_cancel: job.can_cancel(),
                project: match &job.readback {
                    Readback::Found(project) => Some(project.as_str()),
                    _ => None,
                },
                list_failed: job.readback == Readback::Failed,
            }),
        };
        Some(View {
            attempt: &entry.attempt,
            shown,
        })
    }

    /// The job held for the workspace `workspace_id` on the computer
    /// `machine`, when `principal` started it, as its presses name it.
    pub fn job_ref(&self, principal: &str, machine: &str, workspace_id: &str) -> Option<JobRef> {
        let entry = &self.entries[self.at(machine, workspace_id)?];
        (entry.attempt.principal == principal)
            .then(|| entry.job_ref())
            .flatten()
    }

    fn entry_of(&mut self, job: &JobRef) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| {
            entry.attempt.principal == job.principal
                && entry.attempt.computer == job.computer
                && matches!(&entry.stage, Stage::Job(held) if held.id == job.job_id)
        })
    }

    fn job_of(&mut self, job: &JobRef) -> Option<&mut Job> {
        match &mut self.entry_of(job)?.stage {
            Stage::Job(held) => Some(&mut **held),
            _ => None,
        }
    }

    /// Add pressed with `attempt`: the request to send, once. Refused while
    /// that workspace on that computer has a live job or unanswered Add,
    /// and for a key that went before. Nothing is held before this, so a
    /// form closed before its Add went sends nothing.
    pub fn dispatch(&mut self, attempt: Attempt) -> Result<AddRequest, Busy> {
        let at = self.at(&attempt.computer.machine, &attempt.workspace_id);
        if at.is_some_and(|at| self.entries[at].live()) {
            return Err(Busy::Held);
        }
        if self.keys.contains(&attempt.key) || self.disallowed.contains(&attempt.key) {
            return Err(Busy::KeyUsed);
        }
        if let Some(at) = at {
            self.entries.remove(at);
        }
        self.keys.insert(attempt.key.clone());
        let request = attempt.request.clone();
        self.entries.push(Entry {
            attempt,
            stage: Stage::Sending,
        });
        Ok(request)
    }

    /// The answer to the Add sent with `key` to `computer`.
    pub fn answered(
        &mut self,
        computer: &Computer,
        key: &str,
        answer: Answer<Started, AddRefusal>,
    ) -> Answered {
        let Some(at) = self
            .entries
            .iter()
            .position(|entry| entry.attempt.key == key && entry.attempt.computer == *computer)
        else {
            return Answered::Ignored;
        };
        let entry = &mut self.entries[at];
        if matches!(entry.stage, Stage::Job(_)) {
            // A success came first and stands.
            return Answered::Ignored;
        }
        let first = matches!(entry.stage, Stage::Sending);
        let resolved = |refusal| (true, Answered::Refused(refusal));
        let (remove, answered) = match answer {
            Answer::Reply(started) => {
                entry.stage = Stage::Job(Box::new(Job::new(started.job_id)));
                (false, Answered::Started)
            }
            Answer::Refused(AddRefusal::FolderExists) => resolved(Refusal::FolderExists),
            Answer::Refused(AddRefusal::GitMissing) => resolved(Refusal::GitMissing),
            Answer::Refused(AddRefusal::WorkspaceFolderMissing) => {
                resolved(Refusal::WorkspaceFolderMissing)
            }
            Answer::Refused(AddRefusal::NotConfirmed(why)) => resolved(Refusal::NotConfirmed(why)),
            // The key, or the existing project the request names, belongs to
            // another request: it is never sent again.
            Answer::Refused(
                AddRefusal::KeyReused | AddRefusal::RootKeyConflict | AddRefusal::ProjectNotFound,
            ) => {
                self.disallowed.insert(key.to_owned());
                resolved(Refusal::KeyConflict)
            }
            Answer::Lost(Lost::NotSent) if first => (true, Answered::NotSent),
            // An unknown code doesn't say no job was made, and a Try again
            // that never left leaves the first Add as unanswered as it was.
            Answer::Refused(AddRefusal::Other(_))
            | Answer::Unreadable
            | Answer::Lost(Lost::Unknown | Lost::NotSent) => {
                entry.stage = Stage::Unresolved;
                (false, Answered::Unresolved)
            }
        };
        if remove {
            self.entries.remove(at);
        }
        answered
    }

    /// Try again on an unanswered Add: the same request with the same key,
    /// only for the person who pressed it and the same computer and
    /// pairing.
    pub fn try_again(
        &mut self,
        principal: &str,
        computer: &Computer,
        workspace_id: &str,
    ) -> Option<AddRequest> {
        let at = self.at(&computer.machine, workspace_id)?;
        let entry = &mut self.entries[at];
        if entry.attempt.principal != principal
            || entry.attempt.computer != *computer
            || !matches!(entry.stage, Stage::Unresolved)
            || self.disallowed.contains(&entry.attempt.key)
        {
            return None;
        }
        entry.stage = Stage::Retrying;
        Some(entry.attempt.request.clone())
    }

    /// The person left a job that ended, by Back to form or View project.
    pub fn dismiss(&mut self, principal: &str, job: &JobRef) -> bool {
        if job.principal != principal {
            return false;
        }
        let Some(at) = self.entries.iter().position(|entry| {
            entry.attempt.principal == job.principal
                && entry.attempt.computer == job.computer
                && matches!(&entry.stage, Stage::Job(held) if held.id == job.job_id && held.ended())
        }) else {
            return false;
        };
        self.entries.remove(at);
        true
    }

    /// The computers with a live job of `principal`, each with the job.
    fn live_jobs<'a>(&'a self, principal: &'a str) -> impl Iterator<Item = &'a Entry> + 'a {
        self.entries.iter().filter(move |entry| {
            entry.attempt.principal == principal
                && matches!(&entry.stage, Stage::Job(job) if !job.ended())
        })
    }

    /// What to send now for `principal`'s jobs, each once: the watches to
    /// open, the status reads owed, and the one list read of a job done.
    /// Another person's jobs are parked, and their watches dropped.
    pub fn demand(&mut self, principal: &str, now: Instant) -> Vec<Demand> {
        self.clone_pauses.retain(|_, pauses| {
            pauses.retain(|_, pause| pause.until > now);
            !pauses.is_empty()
        });
        let wanted: BTreeSet<Computer> = self
            .live_jobs(principal)
            .map(|entry| entry.attempt.computer.clone())
            .collect();
        self.watches.retain(|computer, _| wanted.contains(computer));
        let mut demands = Vec::new();
        for computer in wanted {
            let watch = self.watches.entry(computer.clone()).or_insert(Watch {
                state: WatchState::Closed,
                wait: Duration::ZERO,
            });
            let due = match watch.state {
                WatchState::Closed => true,
                WatchState::Waiting(at) => now >= at,
                WatchState::Opening | WatchState::Open => false,
            };
            if due {
                watch.state = WatchState::Opening;
                demands.push(Demand::Watch(computer));
            }
        }
        for entry in &mut self.entries {
            if entry.attempt.principal != principal {
                continue;
            }
            let job_ref = entry.job_ref();
            let Stage::Job(job) = &mut entry.stage else {
                continue;
            };
            let job_ref = job_ref.expect("a job has a reference");
            // The first read waits until the watch was opened, or tried.
            let watched = self
                .watches
                .get(&entry.attempt.computer)
                .is_some_and(|watch| {
                    matches!(watch.state, WatchState::Open | WatchState::Waiting(_))
                });
            if job.owed
                && job.out.is_none()
                && !job.ended()
                && watched
                && job.not_before.is_none_or(|at| now >= at)
            {
                job.owed = false;
                job.reads += 1;
                job.out = Some(job.reads);
                demands.push(Demand::Read(job_ref.clone()));
            }
            if job.readback == Readback::Owed {
                self.readbacks += 1;
                job.readback = Readback::Out(self.readbacks);
                demands.push(Demand::Readback {
                    job: job_ref,
                    read: self.readbacks,
                });
            }
        }
        demands
    }

    /// The one time the app wakes for, if any: the nearest wait before a
    /// watch opens again or a failed read goes again, or the end of a
    /// GitHub wait. Nothing at rest asks for a wake.
    pub fn wake(&self, principal: &str, now: Instant) -> Option<Instant> {
        let watches = self.watches.values().filter_map(|watch| match watch.state {
            WatchState::Waiting(at) => Some(at),
            _ => None,
        });
        let reads = self
            .live_jobs(principal)
            .filter_map(|entry| match &entry.stage {
                Stage::Job(job) if job.owed && job.out.is_none() => job.not_before,
                _ => None,
            });
        watches
            .chain(reads)
            .chain(self.cooldowns.wake(now))
            .chain(
                self.clone_pauses
                    .get(principal)
                    .into_iter()
                    .flat_map(|pauses| pauses.values().map(|pause| pause.until)),
            )
            .filter(|at| *at > now)
            .min()
    }

    /// Whether the watch on `computer` should stay open. The app closes one
    /// that no longer should.
    pub fn wants_watch(&self, computer: &Computer) -> bool {
        self.watches.contains_key(computer)
    }

    fn owe_on(&mut self, computer: &Computer) {
        for entry in &mut self.entries {
            if entry.attempt.computer == *computer
                && let Stage::Job(job) = &mut entry.stage
            {
                job.owe();
            }
        }
    }

    /// The watch on `computer` opened: each of its jobs is read again.
    pub fn watch_opened(&mut self, computer: &Computer) {
        let Some(watch) = self.watches.get_mut(computer) else {
            return;
        };
        if watch.state != WatchState::Opening {
            return;
        }
        watch.state = WatchState::Open;
        self.owe_on(computer);
    }

    /// A notice on `computer`'s watch: each of its jobs is read again, and
    /// the watch's wait starts over.
    pub fn notice(&mut self, computer: &Computer) {
        let Some(watch) = self.watches.get_mut(computer) else {
            return;
        };
        if watch.state != WatchState::Open {
            return;
        }
        watch.wait = Duration::ZERO;
        self.owe_on(computer);
    }

    /// `computer`'s watch ended, or couldn't be opened: `clean` when it
    /// ended as it should. It opens again after its wait.
    pub fn watch_ended(&mut self, computer: &Computer, clean: bool, now: Instant) {
        let Some(watch) = self.watches.get_mut(computer) else {
            return;
        };
        if !matches!(watch.state, WatchState::Opening | WatchState::Open) {
            return;
        }
        watch.wait = if clean {
            REOPEN_AFTER
        } else {
            (watch.wait * 2).clamp(REOPEN_AFTER, LONGEST_WAIT)
        };
        watch.state = WatchState::Waiting(now + watch.wait);
    }

    /// The answer to a status read of `job`.
    pub fn job_read(&mut self, job: &JobRef, answer: Answer<JobStatus, String>, now: Instant) {
        let Some(held) = self.job_of(job) else {
            return;
        };
        let Some(number) = held.out.take() else {
            return;
        };
        if held.ended() {
            return;
        }
        let rechecking = std::mem::take(&mut held.rechecking_unreadable);
        match answer {
            Answer::Reply(status) => {
                held.progress_failed = false;
                held.wait = Duration::ZERO;
                held.not_before = None;
                let fresh = held.fresh_after.is_none_or(|after| number > after);
                held.take(status, fresh);
                self.pause_clones(job, now);
            }
            failure => {
                if rechecking || matches!(failure, Answer::Unreadable) {
                    held.unreadable = if rechecking {
                        UNREADABLE_ATTEMPTS
                    } else {
                        held.unreadable + 1
                    };
                    if held.ended() {
                        held.owed = false;
                        held.not_before = None;
                        held.cancel = Cancel::None;
                        return;
                    }
                }
                held.progress_failed = true;
                held.wait = (held.wait * 2).clamp(REOPEN_AFTER, LONGEST_WAIT);
                held.not_before = Some(now + held.wait);
                held.owed = true;
            }
        }
    }

    /// Cancel clone held to its end by `principal`, as drawn for `job`:
    /// the cancel to send, once. `offered` is whether the computer still
    /// offers it. Nothing for another person's job, a job registering its
    /// project or ended, one whose cancel is waiting or unconfirmed, or one
    /// whose last cancel was lost or refused until a status read sent since
    /// has answered ([`JobView::can_cancel`]).
    pub fn cancel(&mut self, principal: &str, job: &JobRef, offered: bool) -> Option<Request> {
        if job.principal != principal || !offered {
            return None;
        }
        let held = self.job_of(job)?;
        if !held.can_cancel() {
            return None;
        }
        held.cancel = Cancel::Pending;
        Some(folder_jobs::folder_cancel(&held.id))
    }

    /// The answer to `job`'s cancel. The job's own status decides what it
    /// shows: a job that ended before the cancel came shows its actual end.
    pub fn cancel_answered(
        &mut self,
        job: &JobRef,
        answer: Answer<JobStatus, CancelRefusal>,
        now: Instant,
    ) {
        let Some(held) = self.job_of(job) else {
            return;
        };
        if held.cancel != Cancel::Pending || held.ended() {
            return;
        }
        match answer {
            // The cancel's own answer is the status after the cancel came.
            Answer::Reply(status) => {
                held.take(status, true);
                self.pause_clones(job, now);
            }
            // Not a lost cancel: nothing is claimed about it. Cancel stays
            // off until a status read sent after this refusal answers.
            Answer::Refused(CancelRefusal::NotCancellable) => {
                held.cancel = Cancel::None;
                held.await_fresh();
            }
            Answer::Refused(CancelRefusal::Other(_))
            | Answer::Unreadable
            | Answer::Lost(Lost::Unknown) => {
                held.cancel = Cancel::Unconfirmed { confirmed: false };
                held.await_fresh();
            }
            Answer::Lost(Lost::NotSent) => held.cancel = Cancel::None,
        }
    }

    /// Check again pressed by `principal` on `job`: after a lost cancel,
    /// one more status read; after a list read that didn't show the
    /// project, one more list read. Never a cancel or an Add.
    pub fn check_again(&mut self, principal: &str, job: &JobRef) -> bool {
        if job.principal != principal {
            return false;
        }
        let Some(held) = self.job_of(job) else {
            return false;
        };
        if held.unreadable == UNREADABLE_ATTEMPTS {
            held.unreadable = 0;
            held.rechecking_unreadable = true;
            held.wait = Duration::ZERO;
            held.await_fresh();
            true
        } else if matches!(held.cancel, Cancel::Unconfirmed { .. }) {
            held.owe();
            true
        } else if held.readback == Readback::Failed {
            held.readback = Readback::Owed;
            true
        } else {
            false
        }
    }

    /// The answer to the list read numbered `read` for a job done: the
    /// project shows when the list has exactly one project of the id the
    /// job added, in the job's workspace. A project of the same name or
    /// folder never stands in for it. `None` when the read failed.
    pub fn readback(&mut self, job: &JobRef, read: u64, listing: Option<&Listing>) {
        let Some(entry) = self.entry_of(job) else {
            return;
        };
        let workspace = entry.attempt.workspace_id.clone();
        let Stage::Job(held) = &mut entry.stage else {
            return;
        };
        if held.readback != Readback::Out(read) {
            return;
        }
        let Some(JobState::Done(added)) = held.status.as_ref().map(|status| &status.state) else {
            return;
        };
        let mut rows = listing
            .and_then(|listing| listing.projects.as_ref())
            .into_iter()
            .flatten()
            .filter(|project| project.id() == Some(added.project_id.as_str()));
        held.readback = match (rows.next(), rows.next()) {
            (Some(project), None)
                if project.workspace_id.as_deref() == Some(workspace.as_str()) =>
            {
                Readback::Found(added.project_id.clone())
            }
            _ => Readback::Failed,
        };
    }
}

#[cfg(test)]
mod tests;

//! The import sheet's reads, watch and writes (Importing from Magic Context
//! 0.49), shared by every window.
//!
//! - **While Settings or the Projects place is in sight**, or the sheet is
//!   open: Magic Context's scan is read once, and Prefrontal's list of
//!   imports, so those places know whether to offer the sheet. Scan again
//!   reads it anew; nothing is read on a timer.
//! - **When the sheet opens, and after an import has ended**: how many
//!   memories and notes each project has left to bring, once each time,
//!   where this computer's Magic Context can say.
//! - **While a project page needs them**: routing's model lists, once per
//!   harness, as the hire form reads them. A list is read again once the
//!   program its chats run in became ready, and while a page is shown on
//!   which it leaves a Fonso without a model.
//! - **While the sheet shows a run**: the run's watch (`import.watch`),
//!   reopened after a growing pause when it fails, and closed once the run
//!   has ended or no sheet shows it. A run goes on without the sheet.
//! - **Writes** go out once, after the person's press passed the input gate:
//!   the press on Import sends the registry changes its projects need, then
//!   the start; a row's Try again sends its retry. None is sent again on its
//!   own. A launch whose step failed keeps the steps that went through, so
//!   the next press sends only what remains, with the same bytes.
//! - **After a Try again whose answer got lost**, or that was refused because
//!   the row isn't stopped: the import is read again, since its watch ended
//!   when the import did and nothing else tells that the row goes on.
//!
//! In a test, `calls` stands in for the modules and answers at once.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use alfonso_core::panes::import049::NOT_CONNECTED;
use alfonso_core::panes::import049::launch::{Launch, Refusal};
use alfonso_core::panes::import049::no_model::{FRESH, look_again};
use alfonso_core::panes::import049::programs::became_ready;
use alfonso_core::panes::import049::setup::{Listing, Models};
use alfonso_core::wire::ask_again::AskAgain;
use alfonso_core::wire::harness_switch::choices_reply;
use alfonso_core::wire::head_model::{Billing, Choice};
use alfonso_core::wire::import_run::{
    self as run, Followed, Notice, RetryFailure, Row, RowKind, RowState, Run, Started,
};
use alfonso_core::wire::mc_import::projects::{self, Projects};
use alfonso_core::wire::mc_import::{self, Failure, Scan};
#[cfg(test)]
use alfonso_core::wire::projects::CheckedCall;
use alfonso_core::wire::projects::Request;
use alfonso_core::wire::{
    Op, REOPEN_AFTER, agent_details, call_options, call_routing, conn::Conn, no_link, retry_wait,
};
use subc_client_rs::{CallError, CatalogList, SubscribeOptions};

use super::Out;
use crate::shown::Shown;
use crate::state::{App, WindowId};

mod find_folders;

/// Stands in for the modules in a test: answers a request at once.
#[cfg(test)]
pub(crate) type Calls =
    std::sync::Arc<dyn Fn(Op, &serde_json::Value) -> Result<Vec<u8>, CallError> + Send + Sync>;

pub(crate) enum Event {
    Scanned(Result<Scan, Failure>),
    Rescanned(u64, Result<(Scan, Projects), Failure>),
    /// What each project has left to bring, by the number of the read.
    Counted(u64, Result<Projects, Failure>),
    Listed(Result<Vec<Run>, agent_details::Failure>),
    /// Routing's models for a harness, by the number of the read.
    Models(
        &'static str,
        u64,
        Result<alfonso_core::wire::head_model::Choices, String>,
    ),
    Notice(u64, String, Notice),
    /// The run as one read of it gave it, taken only while no frame of
    /// the watch has: the watch's own frames are newer.
    Status(u64, String, Box<Run>),
    /// The run's watch can't follow it: Prefrontal doesn't know it.
    Lost(u64, String),
    Launched(Box<Launch>, Result<Started, Refusal>),
    /// A row's Try again, by the import and the row.
    Retried(String, String, Result<Box<Row>, RetryFailure>),
    /// An import as the read after an uncertain Try again gave it, by its id
    /// and the number of the read.
    Checked(String, u64, Result<Box<Run>, agent_details::Failure>),
    /// The folders looked for on this computer, each with whether it is gone.
    Folders(Vec<(String, bool)>),
    FoundFolders(WindowId, String, find_folders::Matches),
}

/// What a launch or a retry came back with, for the sheet that sent it.
pub(crate) enum Answer {
    Launched(Box<Launch>, Result<Started, Refusal>),
    Retried(String, Result<(), RetryFailure>),
}

/// How long a read of an import that failed waits before it goes again, while
/// the person waits to hear whether a Try again went through.
const CHECK_AGAIN: Duration = Duration::from_secs(5);

/// The rows whose Try again may have gone through although no answer says so,
/// by their import, and the reads that find out.
struct Checks {
    rows: BTreeMap<String, BTreeSet<String>>,
    /// How many reads were sent. Only the newest one's answer counts.
    reads: u64,
    /// The import that one is on its way for.
    reading: Option<String>,
    again: AskAgain<String, Instant>,
}

impl Default for Checks {
    fn default() -> Self {
        Self {
            rows: BTreeMap::new(),
            reads: 0,
            reading: None,
            again: AskAgain::pausing_at_most(CHECK_AGAIN),
        }
    }
}

/// The reads of one of routing's model lists.
#[derive(Default)]
struct ModelRead {
    /// How many were sent. Only the newest one's answer counts.
    number: u64,
    sending: bool,
    /// How many failed in a row.
    failures: u32,
    /// The program its chats run in became ready since, so the list held is
    /// from before.
    old: bool,
    /// When a page that finds no model in the list has it read again.
    again: Option<Instant>,
    /// How many answers in a row were empty while a page was shown, and since
    /// when.
    empty: u32,
    since: Option<Instant>,
}

/// What the sheet has read and sent, shared by every window.
#[derive(Default)]
pub(crate) struct Held {
    /// The last scan, or why it couldn't be read; none before one answered.
    pub scan: Option<Result<Scan, Failure>>,
    pub scanning: bool,
    /// How many imports started or ended so far, how many of them the last
    /// scan sent came after, and how many the one held did.
    imports: u64,
    scan_sent: u64,
    scan_after: u64,
    /// Whether an import started that nothing has told of since. Until then it
    /// isn't known to run, and a scan would only say what it said before.
    starting: bool,
    /// The imports Prefrontal holds, running first; none before the list
    /// answered.
    pub runs: Option<Vec<Run>>,
    listing: bool,
    /// Routing's model lists, by the harness an Alfonso runs on.
    pub models: Models,
    model_reads: BTreeMap<&'static str, ModelRead>,
    /// The programs last seen that weren't ready.
    unready: BTreeSet<&'static str>,
    /// The harnesses whose program became ready less than [`FRESH`] ago,
    /// and when. It may still be starting for the first time.
    pub fresh: BTreeSet<&'static str>,
    ready_at: BTreeMap<&'static str, Instant>,
    /// The folders of projects to come that this computer looked for, each
    /// with whether it is gone.
    folders: BTreeMap<String, bool>,
    /// Whether the sheet takes a project without a chat, for its memories
    /// and notes: this computer's Prefrontal has to say that it does.
    pub memories_alone: bool,
    /// Whether this computer's registry takes several new projects in one
    /// request, after one check.
    pub registers_together: bool,
    /// Whether the memories of an old project can come by its id.
    pub old_projects: bool,
    /// Whether this computer's Prefrontal takes a speed with a Fonso's model.
    pub speeds: bool,
    /// What each project has left to bring, as Magic Context last said. None
    /// before it answered, and once an import made the numbers old.
    pub projects: Option<Projects>,
    /// Grows with each change of `projects`, so a sheet can tell that it
    /// hasn't gone along with one yet.
    pub projects_version: u64,
    /// Whether this computer's Magic Context says that it can be asked.
    projects_served: bool,
    /// Whether they are to be read, when a sheet next shows.
    projects_due: bool,
    /// How many reads of them were sent, or overtaken by an import. Only the
    /// newest one's answer counts.
    projects_read: u64,
    /// The run a sheet follows, as its watch last said.
    pub followed: Followed,
    /// The last name seen for each supervisor the rows of a followed run
    /// name, by agent id, by the run's id, kept while the run is held: a row
    /// whose supervisor was retired names it so.
    pub supervisors: BTreeMap<String, BTreeMap<String, String>>,
    following: Option<String>,
    follow_number: u64,
    watch_has_run: bool,
    watch: Option<tokio::task::AbortHandle>,
    pub disconnected: bool,
    pub refreshing_run: bool,
    /// Set by a Try again that went through, since the run goes on and its
    /// watch ended with it, and by a connection that came back: the run a
    /// sheet shows is watched anew.
    rewatch: bool,
    checks: Checks,
    /// Whether the list was asked for since a place that offers the sheet
    /// came into sight, so a list that fails isn't asked for again and again.
    listed: bool,
    /// Whether Settings or the Projects place was in sight when last polled.
    offering: bool,
    /// Answers for the sheet that sent them.
    pub answers: Vec<Answer>,
    events: Vec<Event>,
    #[cfg(test)]
    pub(crate) calls: Option<Calls>,
    /// In a test, the folders that are gone.
    #[cfg(test)]
    pub(crate) gone: BTreeSet<String>,
}

impl Held {
    /// Whether `folder` was looked for and isn't there.
    pub(crate) fn folder_gone(&self, folder: &str) -> bool {
        self.folders.get(folder) == Some(&true)
    }

    /// For a scene, which has no installation to follow: the program behind
    /// `harness` counts as one that became ready a moment ago.
    pub(crate) fn seed_fresh(&mut self, harness: &'static str) {
        self.fresh.insert(harness);
    }

    /// Lets a picture show `folder` as gone.
    pub(crate) fn seed_gone(&mut self, folder: String) {
        self.folders.insert(folder, true);
    }

    pub(crate) fn resumable(&self) -> impl Iterator<Item = &Run> {
        self.runs
            .iter()
            .flatten()
            .filter(|run| alfonso_core::panes::import049::run::resumable(run))
    }

    /// A stopped row can become retryable after a service update. Its
    /// previous watch is finished and won't tell the sheet about that.
    pub(crate) fn revisit(&mut self) {
        if !self.listing {
            self.listed = false;
        }
    }

    /// The sheet opens: the numbers beside its projects are read anew.
    pub(crate) fn recount(&mut self) {
        self.projects_due = true;
    }

    /// Lets a test read the numbers, as a module catalog that lists the
    /// operation does.
    #[cfg(test)]
    pub(crate) fn countable(&mut self) {
        self.projects_served = true;
    }

    /// The scan and the numbers held, and those on their way, are from before
    /// an import.
    fn outdated(&mut self) {
        self.imports += 1;
        self.projects = None;
        self.projects_version += 1;
        self.projects_read += 1;
    }

    /// Whether the scan held still offers the chats of an import that ended.
    /// One that goes on has the sheet show itself, and changes more.
    fn scan_is_old(&self) -> bool {
        self.scan_after != self.imports && !self.starting && self.running().is_none()
    }

    /// After an import that took no chat, the scan held offers just what
    /// there is, and the person can go back to it at once. A row that stopped
    /// after its Fonso was made has taken its chat, too.
    fn keep_scan_if_no_chat_came(&mut self) {
        let came = |run: &Run| {
            (run.rows.iter()).any(|row| {
                row.kind == RowKind::Chat && (row.state == RowState::Done || row.agent_id.is_some())
            })
        };
        if !self.followed.run.as_ref().is_some_and(came) {
            self.scan_after = self.imports;
        }
    }

    /// The scan for a sheet that starts at its first page: none while the one
    /// held is from before an import, so that no chat is offered twice.
    pub(crate) fn fresh_scan(&self) -> Option<&Result<Scan, Failure>> {
        self.scan.as_ref().filter(|_| !self.scan_is_old())
    }

    /// Whether an answer is waiting that can change the chats' page.
    pub(crate) fn recounted(&self) -> bool {
        self.events
            .iter()
            .any(|event| matches!(event, Event::Counted(..) | Event::Rescanned(_, Ok(_))))
    }

    fn run_ended(&self) -> bool {
        self.followed
            .run
            .as_ref()
            .is_some_and(|run| run.state.ended())
    }

    /// Whether a run is going, by the list or the run followed.
    pub(crate) fn running(&self) -> Option<&Run> {
        self.followed
            .run
            .as_ref()
            .filter(|run| !run.state.ended())
            .or_else(|| {
                self.runs.iter().flatten().find(|run| {
                    !run.state.ended()
                        && self
                            .followed
                            .run
                            .as_ref()
                            .is_none_or(|seen| seen.import_id != run.import_id)
                })
            })
    }

    /// The run with id `id`: the one followed, else as the list gave it.
    pub(crate) fn run(&self, id: &str) -> Option<&Run> {
        run_in(&self.followed, self.runs.as_deref(), id)
    }

    /// Whether a read is still to say if the Try again of row `row` of import
    /// `id` went through.
    pub(crate) fn checking(&self, id: &str, row: &str) -> bool {
        self.checks
            .rows
            .get(id)
            .is_some_and(|rows| rows.contains(row))
    }

    /// Notes that the Try again of `row` may have gone through. A read sent
    /// before it says nothing of it, so another one goes.
    fn check(&mut self, id: String, row: String) {
        if self.checks.reading.as_ref() == Some(&id) {
            self.checks.reading = None;
        }
        self.checks.again.answered(&id);
        self.checks.rows.entry(id).or_default().insert(row);
    }

    /// Takes the read that says what became of each Try again of import `id`.
    fn checked(
        &mut self,
        id: String,
        number: u64,
        reply: Result<Box<Run>, agent_details::Failure>,
        now: Instant,
    ) -> bool {
        if number != self.checks.reads || self.checks.reading.as_ref() != Some(&id) {
            return false;
        }
        self.checks.reading = None;
        let (run, refused) = match reply {
            Ok(run) if run.import_id == id => (Some(*run), None),
            Err(agent_details::Failure::Refused(code)) if code == "import_not_found" => {
                (None, Some(code))
            }
            _ => {
                self.checks.again.failed(id, now);
                return false;
            }
        };
        self.checks.again.answered(&id);
        let mut through = false;
        for row in self.checks.rows.remove(&id).unwrap_or_default() {
            let went = run
                .as_ref()
                .is_some_and(|run| run::retry_went_through(run, &row));
            through |= went;
            let result = match &refused {
                _ if went => Ok(()),
                Some(code) => Err(RetryFailure::Refused {
                    code: code.clone(),
                    message: String::new(),
                    cannot_ask: false,
                }),
                None => Err(RetryFailure::Unanswered),
            };
            self.answers.push(Answer::Retried(row, result));
        }
        let followed = self.following.as_ref() == Some(&id)
            || (self.followed.run.as_ref()).is_some_and(|held| held.import_id == id);
        if let Some(run) = run.filter(|_| followed) {
            let had_ended = self.run_ended();
            let ended = run.state.ended();
            self.followed.take(run);
            self.rewatch |= !ended;
            if had_ended && ended && through {
                // The row started and finished while nothing followed it.
                self.import_ended();
            }
        }
        true
    }

    /// An import ended, so what was read before it is old.
    fn import_ended(&mut self) {
        self.outdated();
        self.keep_scan_if_no_chat_came();
        self.projects_due = true;
    }

    /// Seeds what a scene shows, with no daemon.
    pub(crate) fn seed(&mut self, scan: Scan, models: Models, run: Option<Run>) {
        self.scan = Some(Ok(scan));
        self.runs = Some(Vec::new());
        self.models = models;
        self.followed.run = run;
    }
}

/// What the modules of this computer say that they can do for an import.
#[derive(Clone, Copy)]
pub(super) struct Offers {
    /// A project can come without a chat.
    pub memories_alone: bool,
    /// The numbers beside the projects can be read.
    pub counted: bool,
    /// Several projects are registered in one request.
    pub together: bool,
    /// A Fonso's model can name its speed.
    pub speeds: bool,
    /// An old project's memories can come by its id.
    pub old_projects: bool,
}

impl Offers {
    pub(super) fn of(catalog: &CatalogList) -> Self {
        use alfonso_core::panes::import049::{counts, launch, memories, places, setup};
        Self {
            memories_alone: memories::offered(catalog),
            counted: counts::served(catalog),
            together: launch::together::served(catalog),
            speeds: setup::speeds_offered(catalog),
            old_projects: places::offered(catalog),
        }
    }
}

/// Takes what the newest module catalog says of an import.
pub(super) fn observe_offers(data: &mut super::Data, offers: Offers) {
    Shown::apply(&mut data.import049, |held| {
        held.projects_served = offers.counted;
        let stands = |held: &Held| {
            (
                held.memories_alone,
                held.registers_together,
                held.old_projects,
            )
        };
        let before = stands(held);
        held.memories_alone = offers.memories_alone;
        held.old_projects = offers.old_projects;
        held.registers_together = offers.together;
        if std::mem::replace(&mut held.speeds, offers.speeds) != offers.speeds {
            // The lists held were cut to what could be sent before.
            for read in held.model_reads.values_mut() {
                read.old = true;
            }
        }
        before != stands(held)
    });
}

/// Whether calls can go out: the app has its link, or a test stands in.
pub(crate) fn can_call(s: &App) -> bool {
    if Shown::peek(&s.data.import049).disconnected {
        return false;
    }
    #[cfg(test)]
    if Shown::peek(&s.data.import049).calls.is_some() {
        return true;
    }
    s.live
        .as_ref()
        .is_some_and(|live| !live.consumer.asking() && live.consumer.get().is_some())
}

fn deliver(out: &Out, event: Event) {
    out.change(move |data| Shown::quiet(&mut data.import049).events.push(event));
}

/// The connection came back: the run that a sheet shows is read and watched
/// anew, since what its watch said last is from before, and so are the lists
/// that couldn't be read.
pub(super) fn connection_changed(data: &mut super::Data, restored: bool) {
    Shown::apply(&mut data.import049, |held| {
        let changed = held.disconnected == restored;
        held.disconnected = !restored;
        if !restored {
            held.follow_number += 1;
            if let Some(task) = held.watch.take() {
                task.abort();
            }
            return changed;
        }
        held.rewatch = true;
        let refreshing = held.following.is_some() && !held.refreshing_run;
        held.refreshing_run |= refreshing;
        held.checks.again.all_at_once();
        held.revisit();
        let before = held.models.len();
        held.models
            .retain(|_, list| !matches!(list, Listing::Failed(_)));
        changed || refreshing || held.models.len() != before
    });
}

/// Looks for `folders` on this computer, away from the window's thread: a
/// drive that is slow or gone can take its time. One that can't be looked at
/// isn't taken for gone.
pub(crate) fn look_for_folders(s: &mut App, folders: BTreeSet<String>) {
    #[cfg(test)]
    if test_calls(s).is_some() {
        let gone = &Shown::peek(&s.data.import049).gone;
        let looked = folders
            .into_iter()
            .map(|folder| (gone.contains(&folder), folder))
            .map(|(gone, folder)| (folder, gone))
            .collect();
        return recorded(s, Event::Folders(looked));
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn_blocking(move || {
        let gone = |folder: &str| {
            std::fs::metadata(folder)
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        };
        let looked = folders
            .into_iter()
            .map(|folder| (gone(&folder), folder))
            .map(|(gone, folder)| (folder, gone))
            .collect();
        deliver(&out, Event::Folders(looked));
    });
}

/// A slow or unreachable directory never holds up a window.
pub(crate) fn find_folders(
    s: &mut App,
    which: WindowId,
    ticket: String,
    parent: String,
    old: Vec<String>,
) {
    let Some(live) = s.live.as_ref() else { return };
    let out = live.out.clone();
    live.runtime.spawn_blocking(move || {
        let matches = find_folders::find(std::path::Path::new(&parent), old);
        deliver(&out, Event::FoundFolders(which, ticket, matches));
    });
}

/// Runs `call` on the app's runtime with the link's consumer and hands its
/// event to the window, or in a test answers it at once from `calls`. Without
/// a link it hands over `unsent`, so that whoever asked never waits for an
/// answer to a call that didn't go.
fn spawn<F, Fut>(s: &mut App, unsent: Event, call: F)
where
    F: FnOnce(std::sync::Arc<subc_client_rs::SubcConsumer>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Event> + Send + 'static,
{
    let linked = s
        .live
        .as_ref()
        .and_then(|live| Some((live, live.consumer.get()?.clone())));
    let Some((live, consumer)) = linked else {
        Shown::quiet(&mut s.data.import049).events.push(unsent);
        s.wake_for_poll();
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let event = call(consumer).await;
        deliver(&out, event);
    });
}

/// The modules a test stands in for, when it does.
#[cfg(test)]
fn test_calls(s: &App) -> Option<Calls> {
    Shown::peek(&s.data.import049).calls.clone()
}

/// Takes an event a test's calls answered at once.
#[cfg(test)]
fn recorded(s: &mut App, event: Event) {
    Shown::quiet(&mut s.data.import049).events.push(event);
    s.wake_for_poll();
}

/// Answers a future whose calls a test answered at once.
#[cfg(test)]
fn ready<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::task::{Context, Poll, Waker};
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("a recorded call answers at once"),
    }
}

/// The scan held is from before an import that this app didn't see, so the
/// first page has it read anew.
pub(crate) fn scan_is_old(s: &mut App) {
    Shown::quiet(&mut s.data.import049).outdated();
}

/// Reads Magic Context's scan, every page of it.
pub(crate) fn scan(s: &mut App) {
    let held = Shown::quiet(&mut s.data.import049);
    held.scanning = true;
    held.scan_sent = held.imports;
    #[cfg(test)]
    if let Some(calls) = test_calls(s) {
        let event = Event::Scanned(ready(mc_import::scan_using(
            |params| std::future::ready(calls(Op::McImportScan, &params)),
            |_| std::future::ready(()),
        )));
        return recorded(s, event);
    }
    let unsent = Event::Scanned(Err(Failure::Unreachable(NOT_CONNECTED.into())));
    spawn(s, unsent, |consumer| async move {
        Event::Scanned(mc_import::scan(&consumer).await)
    });
}

/// Keep both previous lists visible until a scan of the drive can replace
/// them together. The scan alone doesn't say which folders are reachable.
pub(crate) fn rescan_folders(s: &mut App) {
    let held = Shown::quiet(&mut s.data.import049);
    if !held.projects_served || !held.memories_alone {
        return scan(s);
    }
    held.scanning = true;
    held.scan_sent = held.imports;
    held.projects_due = false;
    held.projects_read += 1;
    let read = held.projects_read;
    #[cfg(test)]
    if let Some(calls) = test_calls(s) {
        let scan = ready(mc_import::scan_using(
            |params| std::future::ready(calls(Op::McImportScan, &params)),
            |_| std::future::ready(()),
        ));
        let counts = || {
            ready(projects::projects_using(
                |params| std::future::ready(calls(Op::McImportProjects, &params)),
                |_| std::future::ready(()),
            ))
        };
        return recorded(
            s,
            Event::Rescanned(read, scan.and_then(|scan| Ok((scan, counts()?)))),
        );
    }
    let unsent = Event::Rescanned(read, Err(Failure::Unreachable(NOT_CONNECTED.into())));
    spawn(s, unsent, move |consumer| async move {
        let (scan, counts) = tokio::join!(mc_import::scan(&consumer), projects::read(&consumer));
        Event::Rescanned(read, scan.and_then(|scan| Ok((scan, counts?))))
    });
}

/// Reads how much each project has left to bring.
fn count(s: &mut App) {
    let held = Shown::quiet(&mut s.data.import049);
    held.projects_due = false;
    held.projects_read += 1;
    let read = held.projects_read;
    #[cfg(test)]
    if let Some(calls) = test_calls(s) {
        let event = Event::Counted(
            read,
            ready(projects::projects_using(
                |params| std::future::ready(calls(Op::McImportProjects, &params)),
                |_| std::future::ready(()),
            )),
        );
        return recorded(s, event);
    }
    let unsent = Event::Counted(read, Err(Failure::Unreachable(NOT_CONNECTED.into())));
    spawn(s, unsent, move |consumer| async move {
        Event::Counted(read, projects::read(&consumer).await)
    });
}

/// Reads Prefrontal's list of imports.
fn list(s: &mut App) {
    let held = Shown::quiet(&mut s.data.import049);
    held.listing = true;
    held.listed = true;
    let request = run::list();
    #[cfg(test)]
    if let Some(calls) = test_calls(s) {
        let event = Event::Listed(run::list_reply(calls(request.op(), request.params())));
        return recorded(s, event);
    }
    let unsent = Event::Listed(run::list_reply(Err(no_link())));
    spawn(s, unsent, move |consumer| async move {
        Event::Listed(run::list_reply(request.call(&consumer).await))
    });
}

/// Reads routing's models for Alfonsos on `harness` of `runner`. A list held
/// from before stays in place until the answer comes.
fn read_models(s: &mut App, runner: &'static str, harness: &'static str) {
    let held = Shown::quiet(&mut s.data.import049);
    let read = held.model_reads.entry(harness).or_default();
    if !held.models.contains_key(harness) {
        // A page that comes into sight counts its empty answers from none.
        (read.empty, read.since) = (0, None);
        held.models.insert(harness.into(), Listing::InFlight);
    }
    read.number += 1;
    read.sending = true;
    read.old = false;
    read.again = None;
    let number = read.number;
    // The hire form's read of what routing serves on a harness, for the
    // runner an imported chat's Alfonso runs on.
    let params = serde_json::json!({"runner_module": runner, "harness": harness});
    #[cfg(test)]
    if let Some(calls) = test_calls(s) {
        let event = Event::Models(
            harness,
            number,
            choices_reply(calls(Op::RoutingHeadChoices, &params)),
        );
        return recorded(s, event);
    }
    let unsent = Event::Models(harness, number, choices_reply(Err(no_link())));
    spawn(s, unsent, move |consumer| async move {
        let reply = call_routing(&consumer, Op::RoutingHeadChoices, &params, call_options()).await;
        Event::Models(harness, number, choices_reply(reply))
    });
}

/// Sends what one press on Import authorised: the registry changes still
/// to make, in order, then the start. A step that fails stops the rest.
pub(crate) fn launch(s: &mut App, launch: Launch) {
    let names = launch.projects.clone();
    #[cfg(test)]
    if let Some(calls) = test_calls(s) {
        let mut launch = launch;
        let registered = ready(launch.register(|request| {
            let body: serde_json::Value = serde_json::from_slice(&request.body()).unwrap();
            std::future::ready(calls(request.op(), &body["params"]).map_err(CheckedCall))
        }));
        if let Err(refusal) = registered {
            return recorded(s, Event::Launched(Box::new(launch), Err(refusal)));
        }
        let start = launch.start().clone();
        let result = run::start_reply(calls(start.op(), start.params()))
            .map_err(|failure| Refusal::of(&failure, &names));
        return recorded(s, Event::Launched(Box::new(launch), result));
    }
    let unsent = Event::Launched(Box::new(launch.clone()), Err(Refusal::unsent()));
    spawn(s, unsent, move |consumer| async move {
        let mut launch = launch;
        let call = |request: Request| {
            let consumer = consumer.clone();
            async move { request.call_checked(&consumer).await }
        };
        if let Err(refusal) = launch.register(call).await {
            return Event::Launched(Box::new(launch), Err(refusal));
        }
        let result = run::start_reply(launch.start().call(&consumer).await)
            .map_err(|failure| Refusal::of(&failure, &names));
        Event::Launched(Box::new(launch), result)
    });
}

/// Sends a row's Try again, which one press authorised.
pub(crate) fn retry(
    s: &mut App,
    request: agent_details::Request,
    import: String,
    row: String,
    epoch: u64,
) {
    #[cfg(test)]
    if let Some(calls) = test_calls(s) {
        let event = Event::Retried(
            import,
            row,
            run::retry_reply(calls(request.op(), request.params())).map(Box::new),
        );
        return recorded(s, event);
    }
    let unsent = Event::Retried(
        import.clone(),
        row.clone(),
        run::retry_reply(Err(no_link())).map(Box::new),
    );
    spawn(s, unsent, move |consumer| async move {
        let reply = send_retry(&consumer, epoch, &request).await;
        Event::Retried(import, row, run::retry_reply(reply).map(Box::new))
    });
}

/// A library call can reopen a route after a disconnect. Request directly on
/// one route so neither the app nor the library repeats this write.
async fn send_retry(
    consumer: &subc_client_rs::SubcConsumer,
    epoch: u64,
    request: &agent_details::Request,
) -> Result<Vec<u8>, CallError> {
    if consumer.current_epoch() != epoch {
        return Err(no_link());
    }
    let (target, identity, body) = alfonso_core::wire::request(request.op(), request.params());
    let options = request.options();
    let route = consumer
        .open_route(target, identity, options.clone())
        .await?;
    if consumer.current_epoch() != epoch {
        return Err(no_link());
    }
    let reply = consumer.request(&route, body, options).await;
    if consumer.current_epoch() != epoch {
        return Err(no_link());
    }
    reply
}

/// A press takes the same local link on which its button was drawn.
pub(crate) fn retry_epoch(s: &App) -> Option<u64> {
    let reported = s.data.sign_ins_transport_epoch;
    if reported == Some(0) {
        return None;
    }
    #[cfg(test)]
    if test_calls(s).is_some() {
        return Some(reported.unwrap_or(0));
    }
    let consumer = s.live.as_ref()?.consumer.get()?;
    let epoch = consumer.current_epoch();
    reported
        .is_none_or(|reported| reported == epoch)
        .then_some(epoch)
}

/// Reads the import a sheet shows, `id`, when one of its rows was tried again
/// and no answer says whether that went through. The read alone decides it: the
/// retry is never sent a second time.
fn check(s: &mut App, id: &str) {
    let now = crate::gate::now(s);
    let checks = &mut Shown::quiet(&mut s.data.import049).checks;
    if !checks.rows.contains_key(id)
        || checks.reading.as_deref() == Some(id)
        || !checks.again.may_ask(id, now)
    {
        return;
    }
    checks.again.begin(id);
    checks.reads += 1;
    checks.reading = Some(id.to_owned());
    let (id, number) = (id.to_owned(), checks.reads);
    let request = run::status(&id);
    #[cfg(test)]
    if let Some(calls) = test_calls(s) {
        let reply = run::status_reply(calls(request.op(), request.params()));
        return recorded(s, Event::Checked(id, number, reply.map(Box::new)));
    }
    let unsent = Event::Checked(id.clone(), number, Err(agent_details::Failure::Unanswered));
    spawn(s, unsent, move |consumer| async move {
        let reply = run::status_reply(request.call(&consumer).await);
        Event::Checked(id, number, reply.map(Box::new))
    });
}

/// How long until that read goes again after it failed, for the window to look
/// again. `follow` names the import a sheet shows. None without a connection
/// to CortexKit: its coming back has every window look by itself.
pub(crate) fn check_due(s: &App, follow: impl FnOnce() -> Option<String>) -> Option<Duration> {
    let again = &Shown::peek(&s.data.import049).checks.again;
    again.next().filter(|_| can_call(s))?;
    let at = again.pause_ends(&follow()?)?;
    Some(at.saturating_duration_since(crate::gate::now(s)))
}

/// Only the opening that asked for a stopped import can take this reply.
/// It isn't a watch update: the list alone never enables Try again.
pub(crate) struct Resume {
    id: String,
    reply: tokio::sync::oneshot::Receiver<Option<Run>>,
}

impl Resume {
    pub(crate) fn take(&mut self) -> Option<Option<Run>> {
        use tokio::sync::oneshot::error::TryRecvError;
        match self.reply.try_recv() {
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Closed) => Some(None),
            Ok(run) => Some(run.filter(|run| run.import_id == self.id && !run.rows.is_empty())),
        }
    }
}

pub(crate) fn resume(s: &App, id: &str) -> Resume {
    let (send, reply) = tokio::sync::oneshot::channel();
    let handle = Resume {
        id: id.into(),
        reply,
    };
    let request = run::status(id);
    #[cfg(test)]
    if let Some(calls) = test_calls(s) {
        let _ = send.send(run::status_reply(calls(request.op(), request.params())).ok());
        return handle;
    }
    if let Some(live) = s.live.as_ref()
        && let Some(consumer) = live.consumer.get().cloned()
    {
        let wake = live.out.waker.clone();
        live.runtime.spawn(async move {
            let run = run::status_reply(request.call(&consumer).await).ok();
            if send.send(run).is_ok() {
                wake();
            }
        });
    }
    handle
}

/// What a read of run `id` answered, as an event for the window.
fn status_event(
    number: u64,
    id: String,
    reply: Result<Run, agent_details::Failure>,
) -> Option<Event> {
    match reply {
        Ok(run) => Some(Event::Status(number, id, Box::new(run))),
        Err(agent_details::Failure::Refused(code)) if code == "import_not_found" => {
            Some(Event::Lost(number, id))
        }
        Err(_) => None,
    }
}

/// Reads run `id` once, so the sheet shows it whole whatever shape the
/// watch's first frame takes.
fn status(s: &mut App, number: u64, id: String) {
    let request = run::status(&id);
    #[cfg(test)]
    if let Some(calls) = test_calls(s) {
        if let Some(event) = status_event(
            number,
            id,
            run::status_reply(calls(request.op(), request.params())),
        ) {
            recorded(s, event);
        }
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        if let Some(event) =
            status_event(number, id, run::status_reply(request.call(&consumer).await))
        {
            deliver(&out, event);
        }
    });
}

/// Follows run `id` while a sheet shows it: the whole run first, then each
/// change. The watch reopens after a pause when it ends before the run has,
/// and stops once the run has ended or Prefrontal doesn't know it.
fn follow(s: &mut App, id: String) {
    let held = Shown::quiet(&mut s.data.import049);
    held.following = Some(id.clone());
    held.rewatch = false;
    held.follow_number += 1;
    held.watch_has_run = false;
    let number = held.follow_number;
    status(s, number, id.clone());
    #[cfg(test)]
    if let Some(calls) = test_calls(s) {
        let event = match calls(Op::CoreImportWatch, &run::watch_params(&id)) {
            Ok(bytes) => match run::notice(&bytes) {
                Ok(notice) => Event::Notice(number, id, notice),
                Err(_) => return,
            },
            Err(CallError::Module(refusal)) if refusal.code == "import_not_found" => {
                Event::Lost(number, id)
            }
            Err(_) => return,
        };
        return recorded(s, event);
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let Some(conn) = live.here_conn() else {
        return;
    };
    let out = live.out.clone();
    let task = live.runtime.spawn(watch(conn, out, number, id));
    Shown::quiet(&mut s.data.import049).watch = Some(task.abort_handle());
}

async fn watch(conn: Conn, out: Out, number: u64, id: String) {
    let mut failures = 0u32;
    loop {
        let mut ended_run = false;
        let ended = match conn
            .watch(
                Op::CoreImportWatch,
                &run::watch_params(&id),
                SubscribeOptions::default(),
            )
            .await
        {
            Ok(mut watch) => {
                while let Some(bytes) = watch.next().await {
                    match run::notice(&bytes) {
                        Ok(notice) => {
                            failures = 0;
                            if let Notice::Run(run) = &notice {
                                ended_run = run.state.ended();
                            }
                            deliver(&out, Event::Notice(number, id.clone(), notice));
                        }
                        Err(error) => alfonso_core::log_line!("import watch: {error}"),
                    }
                }
                // A refusal arrives only as how the stream ended.
                watch.ended().await
            }
            Err(error) => Err(error),
        };
        let pause = match ended {
            // Prefrontal ends the watch after the run has ended.
            Ok(()) if ended_run => return,
            Ok(()) => REOPEN_AFTER,
            Err(CallError::Module(refusal)) if refusal.code == "import_not_found" => {
                deliver(&out, Event::Lost(number, id));
                return;
            }
            Err(error) => {
                alfonso_core::log_line!("import watch {id}: {error}");
                failures = failures.saturating_add(1);
                retry_wait(failures)
            }
        };
        tokio::time::sleep(pause).await;
    }
}

/// Applies what arrived; true when what a window draws changed.
fn arrivals(s: &mut App) -> bool {
    if Shown::peek(&s.data.import049).events.is_empty() {
        return false;
    }
    let events = std::mem::take(&mut Shown::quiet(&mut s.data.import049).events);
    let mut changed = false;
    let now = crate::gate::now(s);
    for event in events {
        if let Event::FoundFolders(which, ticket, matches) = event {
            changed |= crate::dialog::import049::places::take_find(s, which, &ticket, matches);
            continue;
        }
        // An import registers projects and workspaces before it starts, and
        // some of them stand also when the rest or the start was refused.
        if matches!(event, Event::Launched(..)) {
            super::projects::outdated(&mut s.data);
        }
        Shown::apply(&mut s.data.import049, |held| {
            let ended = held.run_ended();
            let mut differs = apply(held, event, now);
            if !ended && held.run_ended() {
                held.import_ended();
                differs = true;
            }
            changed |= differs;
            differs
        });
    }
    changed
}

fn apply(held: &mut Held, event: Event, now: Instant) -> bool {
    match event {
        Event::FoundFolders(..) => false,
        Event::Rescanned(read, result) => match result {
            Ok((scan, projects)) => {
                apply(held, Event::Scanned(Ok(scan)), now)
                    | apply(held, Event::Counted(read, Ok(projects)), now)
            }
            Err(error) => apply(held, Event::Scanned(Err(error)), now),
        },
        Event::Scanned(result) => {
            held.scanning = false;
            // A scan that failed after one that answered keeps the answer,
            // unless an import came in between: Scan again says why only
            // while there is nothing to show.
            let as_new = held.scan_after == held.scan_sent;
            held.scan_after = held.scan_sent;
            if as_new && result.is_err() && matches!(held.scan, Some(Ok(_))) {
                alfonso_core::log_line!("import scan: kept the last scan");
                return true;
            }
            // What the entry and the sheet decide from, without titles or
            // folders, so a log shows why the entry is or isn't offered.
            if let Ok(scan) = &result {
                alfonso_core::log_line!(
                    "import scan: store {:?}, Thalamus {:?}, Model Runner {:?}, {} chats ({} can come), {} OpenCode 1 chats",
                    scan.store.state,
                    scan.listings.thalamus,
                    scan.listings.model_runner,
                    scan.chats.len(),
                    scan.chats.iter().filter(|chat| chat.importable).count(),
                    scan.opencode1_chats
                        .map_or_else(|| "unknown".to_owned(), |count| count.to_string())
                );
            }
            held.scan = Some(result);
            true
        }
        // A read that failed has its line in the log, and the page stays.
        Event::Counted(read, result) => match result {
            Ok(projects)
                if read == held.projects_read && held.projects.as_ref() != Some(&projects) =>
            {
                held.projects = Some(projects);
                held.projects_version += 1;
                true
            }
            _ => false,
        },
        Event::Listed(result) => {
            held.listing = false;
            held.starting = false;
            match result {
                Ok(runs) if held.runs.as_ref() != Some(&runs) => {
                    held.runs = Some(runs);
                    true
                }
                Ok(_) => false,
                Err(_) => false,
            }
        }
        Event::Models(harness, number, result) => {
            let read = held.model_reads.entry(harness).or_default();
            if read.number != number {
                return false;
            }
            read.sending = false;
            let next = match result {
                Ok(choices) => {
                    read.failures = 0;
                    let free = |one: &Choice| one.billing == Billing::Free;
                    let empty = choices.models.iter().all(free);
                    read.empty = if empty { read.empty + 1 } else { 0 };
                    Listing::read(choices, held.speeds)
                }
                Err(why) => {
                    read.failures = read.failures.saturating_add(1);
                    Listing::Failed(why)
                }
            };
            let before = held.models.get(harness);
            // A second read that failed takes no model away.
            let keeps = matches!(&next, Listing::Failed(_))
                && matches!(before, Some(Listing::Read(rows)) if !rows.is_empty());
            if keeps || before == Some(&next) {
                return false;
            }
            held.models.insert(harness.into(), next);
            true
        }
        Event::Folders(looked) => {
            let mut changed = false;
            for (folder, gone) in looked {
                changed |= held.folders.insert(folder, gone).unwrap_or(false) != gone;
            }
            changed
        }
        Event::Notice(number, id, notice) => {
            if held.follow_number != number || held.following.as_deref() != Some(id.as_str()) {
                return false;
            }
            if held
                .followed
                .run
                .as_ref()
                .is_some_and(|run| run.import_id != id)
            {
                held.followed = Followed::default();
            }
            held.starting = false;
            let fresh = if matches!(&notice, Notice::Run(run) if run.import_id == id) {
                held.watch_has_run = true;
                std::mem::take(&mut held.refreshing_run)
            } else {
                false
            };
            held.followed.apply(notice) | fresh
        }
        Event::Status(number, id, run) => {
            if held.follow_number != number
                || held.following.as_deref() != Some(id.as_str())
                || run.import_id != id
                || held.watch_has_run
            {
                return false;
            }
            held.starting = false;
            held.followed.take(*run) | std::mem::take(&mut held.refreshing_run)
        }
        Event::Lost(number, id) => {
            if held.follow_number == number && held.following.as_deref() == Some(id.as_str()) {
                held.watch = None;
                held.starting = false;
            }
            false
        }
        Event::Launched(launch, result) => {
            if let Ok(started) = &result {
                // The sheet shows the new run at once; its watch fills it in.
                held.followed = Followed::default();
                held.starting = true;
                held.outdated();
                alfonso_core::log_line!("import {} started", started.import_id);
            }
            held.answers.push(Answer::Launched(launch, result));
            true
        }
        Event::Retried(import, row, result) => {
            let answer = match result {
                Ok(fresh) => {
                    held.followed.take_row(*fresh);
                    held.rewatch = true;
                    Ok(())
                }
                Err(failure) if failure.may_go_on() => {
                    held.check(import, row);
                    return true;
                }
                Err(failure) => Err(failure),
            };
            held.answers.push(Answer::Retried(row, answer));
            true
        }
        Event::Checked(import, number, reply) => held.checked(import, number, reply, now),
    }
}

/// The run with id `id` among the runs held: the one followed, whose watch
/// is newer than the list, else as the list gave it. This is [`Held::run`]
/// taken by its parts, for a caller that changes another part meanwhile.
fn run_in<'a>(followed: &'a Followed, runs: Option<&'a [Run]>, id: &str) -> Option<&'a Run> {
    followed
        .run
        .as_ref()
        .filter(|run| run.import_id == id)
        .or_else(|| runs.into_iter().flatten().find(|run| run.import_id == id))
}

/// Keeps the fleet's name for each supervisor the rows of the run a sheet
/// follows name by id, as the last seen in that run, so a row whose
/// supervisor is retired later can still name it. With no run followed it
/// does nothing. The run is the one [`Held::run`] gives, so its watch wins
/// over an older copy in the list. The names kept for a run stay while the
/// run is held, so opening its sheet again finds them.
pub(crate) fn remember_supervisors(s: &mut App, follow: Option<&str>) {
    use alfonso_core::panes::import049::run::remember;
    let Some(id) = follow else {
        return;
    };
    let fleet = &Shown::peek(&s.data.fleet).agents;
    let name = |agent: &str| fleet.get(agent).map(|one| one.display_name.as_str());
    // Quiet: a name is kept only while the fleet holds it, and the rows draw
    // the fleet's name while it does, so nothing drawn changes.
    let Held {
        followed,
        runs,
        supervisors,
        ..
    } = Shown::quiet(&mut s.data.import049);
    let Some(run) = run_in(followed, runs.as_deref(), id) else {
        return;
    };
    if let Some(seen) = supervisors.get_mut(id) {
        remember(seen, run, name);
        return;
    }
    let mut seen = BTreeMap::new();
    if remember(&mut seen, run, name) {
        // Names kept for a run no longer held go with it.
        supervisors.retain(|import, _| run_in(followed, runs.as_deref(), import).is_some());
        supervisors.insert(id.to_owned(), seen);
    }
}

/// What every window wants of the import.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wanted {
    /// Settings, the Projects place or the start page is in sight somewhere.
    pub offering: bool,
    /// The sheet is open somewhere.
    pub sheet: bool,
    /// The run a sheet shows, by id.
    pub follow: Option<String>,
    /// The harnesses whose model lists a project page needs, with their
    /// runners.
    pub models: Vec<(&'static str, &'static str)>,
    /// Those whose list leaves a Fonso without a model on a page that is
    /// shown.
    pub unmet: Vec<(&'static str, &'static str)>,
}

/// Has the model lists read again whose program became ready since they were
/// read, whatever they held. One without a model goes at once, so that the
/// page says it is being read; one with models stays until the answer.
fn follow_programs(s: &mut App) -> bool {
    let programs = &Shown::peek(&s.data.harness_programs).programs;
    let old = became_ready(&mut Shown::quiet(&mut s.data.import049).unready, programs);
    let now = crate::gate::now(s);
    let ready_at = &Shown::peek(&s.data.import049).ready_at;
    let over = |at: &Instant| now.saturating_duration_since(*at) >= FRESH;
    let mut changed = false;
    if !old.is_empty() || ready_at.values().any(over) {
        changed = true;
        Shown::apply(&mut s.data.import049, |held| {
            held.ready_at
                .extend(old.iter().map(|harness| (*harness, now)));
            held.ready_at.retain(|_, at| !over(at));
            held.fresh = held.ready_at.keys().copied().collect();
            true
        });
    }
    for harness in old {
        Shown::apply(&mut s.data.import049, |held| {
            if matches!(held.models.get(harness), Some(Listing::Read(rows)) if !rows.is_empty()) {
                held.model_reads.entry(harness).or_default().old = true;
                return false;
            }
            let gone = held.models.remove(harness).is_some();
            changed |= gone;
            gone
        });
    }
    changed
}

/// Has routing's list for `harness` read again, for a press on Try again.
pub(crate) fn read_again(s: &mut App, harness: &str) {
    Shown::apply(&mut s.data.import049, |held| {
        held.models.remove(harness).is_some()
    });
}

/// Marks the model lists that failed or give a Fonso no model to start on to be
/// read again at once:
/// a window with a project's page came forward, and the person may have signed
/// in somewhere meanwhile.
pub(crate) fn look_again_now(s: &mut App) {
    let held = Shown::quiet(&mut s.data.import049);
    for (harness, read) in &mut held.model_reads {
        read.old |= !read.sending
            && match held.models.get(*harness) {
                Some(Listing::Read(rows)) => rows.starts_none(),
                Some(Listing::Failed(_)) => true,
                _ => false,
            };
    }
}

/// Marks the lists to be read again at once that are empty because routing may
/// not see some keys: the person answered the request to let it.
pub(super) fn keys_answered(s: &mut App) {
    let held = Shown::quiet(&mut s.data.import049);
    for (harness, read) in &mut held.model_reads {
        let list = held.models.get(*harness);
        read.old |=
            !read.sending && matches!(list, Some(Listing::Read(rows)) if rows.keys_withheld());
    }
}

/// Reads again the lists that leave a page in sight without a model, a while
/// after their last answer: soon after an empty one ([`look_again`]), and
/// later after each one that failed.
fn read_unmet(s: &mut App, unmet: &[(&'static str, &'static str)]) {
    let now = crate::gate::now(s);
    for &(runner, harness) in unmet {
        let read = Shown::quiet(&mut s.data.import049)
            .model_reads
            .entry(harness)
            .or_default();
        if read.sending {
            continue;
        }
        let since = *read.since.get_or_insert(now);
        let wait = if read.failures > 0 {
            retry_wait(read.failures)
        } else {
            look_again(read.empty, now.saturating_duration_since(since))
        };
        let due = read.old || *read.again.get_or_insert(now + wait) <= now;
        if due {
            read_models(s, runner, harness);
        }
    }
}

/// How long until one of those reads is due, or until a program no longer
/// counts as just installed, for the window to look again.
pub(crate) fn unmet_due(s: &App, unmet: &[(&'static str, &'static str)]) -> Option<Duration> {
    let now = crate::gate::now(s);
    let held = Shown::peek(&s.data.import049);
    unmet
        .iter()
        .flat_map(|(_, harness)| {
            let read = held.model_reads.get(harness).and_then(|read| read.again);
            read.into_iter()
                .chain(held.ready_at.get(harness).map(|at| *at + FRESH))
        })
        .map(|at| at.saturating_duration_since(now))
        .min()
}

/// Starts the reads the windows want, opens or closes the run's watch and
/// applies what arrived. True when a window draws something new.
pub(crate) fn poll(s: &mut App, mut wanted: Wanted) -> bool {
    let changed = arrivals(s) | follow_programs(s);
    wanted.offering |= crate::panes::start::in_sight(s);
    remember_supervisors(s, wanted.follow.as_deref());
    if !can_call(s) {
        return changed;
    }
    let held = Shown::quiet(&mut s.data.import049);
    let arriving = wanted.offering && !held.offering;
    held.offering = wanted.offering;
    if arriving {
        held.listed = false;
    }
    let wants = wanted.offering || wanted.sheet;
    let scanning = held.scanning;
    // Each visit to a place that offers the sheet reads anew whether
    // anything is left to import, and so does the end of an import.
    if wants && !scanning && (held.scan.is_none() || arriving || held.scan_is_old()) {
        scan(s);
    }
    let held = &s.data.import049;
    if wants && !held.listed && !held.listing {
        list(s);
    }
    let held = &s.data.import049;
    if wanted.sheet && held.projects_due && held.projects_served && held.memories_alone {
        count(s);
    }
    for (runner, harness) in wanted.models {
        let held = &s.data.import049;
        let old = held.model_reads.get(harness).is_some_and(|read| read.old);
        if old || !held.models.contains_key(harness) {
            read_models(s, runner, harness);
        }
    }
    read_unmet(s, &wanted.unmet);
    if let Some(id) = wanted.follow.as_deref() {
        check(s, id);
    }
    let held = &s.data.import049;
    let rewatch = held.rewatch && wanted.follow.is_some();
    if held.following != wanted.follow || rewatch {
        let held = Shown::quiet(&mut s.data.import049);
        if let Some(task) = held.watch.take() {
            task.abort();
        }
        held.following = None;
        // A run already seen to end has nothing more to say, until a Try
        // again starts one of its rows anew.
        let ended = wanted.follow.as_ref().is_some_and(|id| {
            held.followed
                .run
                .as_ref()
                .is_some_and(|run| run.import_id == *id && run.state.ended())
        });
        if let Some(id) = wanted.follow.filter(|_| rewatch || !ended) {
            follow(s, id);
        } else {
            held.refreshing_run = false;
        }
    }
    changed
}

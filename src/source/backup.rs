//! Backup and Restore's (engram's) reads, watches and writes for the Backup &
//! Restore place, shared by every window.
//!
//! - **While the place is in sight** in some window: the overview's watch
//!   (`backup.overview_watch`) is open, and the storage, computers, past
//!   runs and restore points are read once on arriving. A watch event that
//!   says a backup finished or the storage changed reads them again; what
//!   was read is not read again on a timer. A read that failed goes again
//!   after a pause that grows ([`AskAgain`]), and at once over a new link or
//!   when the watch is back. Leaving the place closes the watch.
//! - **A restore point opened** reads what it holds, a page at a time.
//! - **A restore or export** is followed by its job's watch (`job.watch`)
//!   until it ends, wherever the person goes in the app.
//! - **Writes** (pause, resume, a restore's or an export's start, a job's
//!   cancel, a deletion, the storage limit, the recovery copy's move) go
//!   out once, after the person's press passed the input gate. A write whose
//!   answer was lost keeps its request key, so pressing again can't do it
//!   twice; engram answers a repeat with its first answer. Those in
//!   `writes`, `recovery` and `setup` are the newer ones; `setup` turns on
//!   backup itself.
//!
//! In a test, `calls` stands in for engram and answers each request at once;
//! a watch is answered with its first event.

mod recovery;
mod removal;
mod setup;
mod writes;

use std::collections::HashMap;
use std::time::Instant;

use alfonso_core::panes::backup::attempt::{Call, Read, Standing};
use alfonso_core::panes::backup::jobs::{self, Action, Job};
use alfonso_core::panes::backup::setup::{Setup, offered};
use alfonso_core::wire::backup::{
    self, Child, Computer, Entry, Failure, JobKind, Overview, Page, PauseAnswer, Place, Plan,
    QuotaAnswer, Restore, RestorePoint, ResumeAnswer, Run, Started, Status, Usage, checked_options,
};
use alfonso_core::wire::{REOPEN_AFTER, ask_again::AskAgain, conn::Conn, outbox, retry_wait};
use subc_client_rs::{CallError, CallOptions, SubscribeOptions};

pub(crate) use recovery::{Moving, recovery_move};
pub(crate) use removal::{Finishing, finish_removal, under_way as finishing};
#[cfg(test)]
pub(crate) use setup::notice;
pub(crate) use setup::{Peer, Peers, can_reach, setup_press};
pub(crate) use writes::{Deleting, delete, export, export_about, preview, set_limit};

use super::{Data, Out};
use crate::shown::Shown;
use crate::state::App;

/// Stands in for engram in a test: answers a request at once.
#[cfg(test)]
pub(crate) type Calls = std::sync::Arc<
    dyn Fn(alfonso_core::wire::Op, &serde_json::Value) -> Result<Vec<u8>, CallError> + Send + Sync,
>;

/// What a restore point, or a folder in one, holds as far as it was read.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Listing {
    /// The parts at a restore point's top.
    pub entries: Vec<Entry>,
    /// The files and folders inside a part.
    pub children: Vec<Child>,
    /// Whether a page has answered, so an empty folder isn't shown before.
    pub read: bool,
    /// The next page's cursor, while more remain.
    pub next: Option<String>,
    pub out: bool,
    /// Why the last page couldn't be read. It isn't asked for again before
    /// the place opens anew or Try again is pressed.
    pub failure: Option<String>,
    /// That is so for as long as the restore point is kept, so asking again
    /// can't help.
    pub settled: bool,
    /// It was read on an earlier visit to the place: its rows stand while
    /// its first page is read afresh.
    pub earlier: bool,
}

/// A write under way, refused or gone through, for the control that sent
/// it. Pause, resume, a restore's start and a cancel are put away once they
/// went through; an export's start, a deletion and a limit are kept, neither
/// out nor refused, so the box that sent them knows to close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Writing {
    pub action: Action,
    /// The request key a press of the same control sends again under, kept
    /// while engram may have taken it.
    pub key: String,
    /// What the write is about: the restore it starts, the job it cancels.
    pub about: String,
    pub out: bool,
    /// Why it didn't go through.
    pub failure: Option<String>,
}

impl Writing {
    /// Whether it went through: answered, and not refused.
    pub(crate) fn done(&self) -> bool {
        !self.out && self.failure.is_none()
    }
}

pub(crate) enum Event {
    Overview(Overview),
    /// The overview's watch ended with a failure, in plain words.
    OverviewFailed(String),
    Usage(Result<Usage, Failure>),
    Computers(Result<Page<Computer>, Failure>),
    History(Result<Page<Run>, Failure>),
    Points(Option<String>, Result<Page<RestorePoint>, Failure>),
    Entries(Place, Option<String>, Result<Page<Entry>, Failure>),
    Children(Place, Option<String>, Result<Page<Child>, Failure>),
    /// A pause or resume answered.
    Toggled(Action, String, Result<(), Failure>),
    /// A restore's start answered.
    Started(Restore, String, String, Result<Started, Failure>),
    /// A job's status, from its watch or a cancel.
    Status(String, Status),
    /// engram doesn't know the job.
    Lost(String),
    /// A cancel answered.
    Cancelled(String, String, Result<Status, Failure>),
    /// A deletion's preview answered, under the key it went out with.
    Previewed(String, Result<Plan, Failure>),
    /// A deletion answered, under its key.
    Deleted(String, Result<Plan, Failure>),
    /// An export's start answered, under its key, for the folder it named.
    Exported(String, String, Result<Started, Failure>),
    /// A storage limit's change answered.
    Limited(String, Result<QuotaAnswer, Failure>),
    /// The recovery copy's move answered, under the key it went out with.
    Moved(String, Result<backup::Moved, Failure>),
    /// Finishing a computer's removal answered, under its key.
    Removed(String, Result<backup::Finished, Failure>),
    /// The overview read once after the move, or a finished removal, answered.
    Reread(Result<Overview, Failure>),
    /// A call that turns on backup, or stops that, answered: on the paired
    /// computer of that fingerprint, or on this one.
    Setup(Option<String>, Call, Result<Setup, Failure>),
    /// The overview read once because such an answer was lost, or because
    /// engram took the call as wrong.
    SetupRead(Option<String>, Read, Result<Overview, Failure>),
    /// What the watch of a paired computer's overview gave, over the link of
    /// that number.
    PeerOverview(String, u64, Overview),
    /// A paired computer turned that watch down over the link of that
    /// number.
    PeerDeclined(String, u64),
}

/// A read the place asks for again by itself after it failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Again {
    Usage,
    Computers,
    History,
    /// The first page of restore points.
    Points,
    /// The page of restore points after those shown.
    OlderPoints,
}

impl Again {
    /// What the place reads once on arriving. The overview has its watch.
    const ON_ARRIVING: [Self; 4] = [Self::Usage, Self::Computers, Self::History, Self::Points];
}

/// What the place has read and sent, shared by every window.
#[derive(Default)]
pub(crate) struct Held {
    /// How backups stand, as the watch last said; none before it has.
    pub overview: Option<Overview>,
    /// Why the overview can't be shown, while the watch fails.
    pub overview_failure: Option<String>,
    pub usage: Option<Usage>,
    pub computers: Option<Vec<Computer>>,
    pub history: Option<Vec<Run>>,
    /// The restore points read so far; none before the first page answered.
    pub points: Option<Vec<RestorePoint>>,
    points_next: Option<String>,
    /// The points read are the whole list: one that isn't there is gone.
    pub points_whole: bool,
    points_out: bool,
    /// The reads that failed, and when each goes again, on the clock all
    /// windows share.
    again: AskAgain<Again, f64>,
    /// The overview's watch failed since it last answered.
    overview_lost: bool,
    /// The link to engram was replaced since the last poll.
    link_new: bool,
    /// Why the restore points couldn't be read, while none were.
    pub points_failure: Option<String>,
    /// What each place inside a restore point holds, as read this visit.
    pub listings: HashMap<Place, Listing>,
    /// The restore or export the place follows.
    pub job: Option<Job>,
    /// The pause or resume under way or refused.
    pub toggle: Option<Writing>,
    /// The restore start under way or refused, from the dialog.
    pub start: Option<Writing>,
    /// The request key of the last restore start that went through, for the
    /// dialog that sent it.
    pub went_through: Option<String>,
    /// The cancel under way or refused.
    pub cancel: Option<Writing>,
    /// The deletion previewed, and sent once the person pressed.
    pub delete: Option<Deleting>,
    /// The export's start under way, refused or gone through.
    pub export: Option<Writing>,
    /// The storage limit's change under way, refused or gone through.
    pub limit: Option<Writing>,
    /// The recovery copy's move under way, or what it came to.
    pub recovery: Option<Moving>,
    /// Finishing the removal of a computer: under way, or what it came to.
    pub removal: Option<Finishing>,
    /// How turning on backup stands on this computer, and the person's own
    /// attempt at it, the same in every window.
    pub setup: Standing,
    /// The same for the paired computers.
    pub peers: Peers,
    /// The reads of the overview that answers about the setup owe.
    owed_reads: Vec<(Option<String>, Read)>,
    /// The watches of the paired computers' overviews.
    links: setup::Links,
    /// Whether a `copied` "no" pause was running as last polled, so the one
    /// poll after its end tells the window's panes to draw again.
    decline_paused_shown: bool,
    /// Whether some window shows the place, as last polled.
    visible: bool,
    /// The overview's watch, open while the place is in sight.
    watch: Option<tokio::task::AbortHandle>,
    /// The job whose watch is open.
    following: Option<String>,
    events: Vec<Event>,
    #[cfg(test)]
    pub(crate) calls: Option<Calls>,
}

impl Held {
    /// The listing of `place`, as read so far.
    pub(crate) fn listing(&self, place: &Place) -> Option<&Listing> {
        self.listings.get(place)
    }

    /// Whether the restore points go on past those shown, and reading them
    /// failed.
    pub(crate) fn older_unread(&self) -> bool {
        self.points_next.is_some() && self.again.has_failed(&Again::OlderPoints)
    }

    /// Notes whether the read that `event` answers goes again, and when. A
    /// list that changed under its cursor has none to read on from.
    fn note_read(&mut self, event: &Event, now: f64) {
        let (read, failed) = match event {
            Event::Usage(result) => (Again::Usage, result.is_err()),
            Event::Computers(result) => (Again::Computers, result.is_err()),
            Event::History(result) => (Again::History, result.is_err()),
            Event::Points(None, result) => {
                if result.is_ok() {
                    // The list starts over, and its next page with it.
                    self.again.answered(&Again::OlderPoints);
                }
                (Again::Points, result.is_err())
            }
            Event::Points(Some(_), result) => {
                let failed = result
                    .as_ref()
                    .is_err_and(|failure| failure.code() != Some("invalid_cursor"));
                (Again::OlderPoints, failed)
            }
            Event::OverviewFailed(_) => {
                self.overview_lost = true;
                return;
            }
            // engram answers again: what failed while it didn't goes now.
            Event::Overview(_) if std::mem::take(&mut self.overview_lost) => {
                self.again.all_at_once();
                return;
            }
            _ => return,
        };
        if failed {
            self.again.failed(read, now);
        } else {
            self.again.answered(&read);
        }
    }

    /// Seeds a next page of restore points that couldn't be read, for a scene.
    pub(crate) fn seed_older_unread(&mut self) {
        self.points_next = Some("next".into());
        self.again.failed(Again::OlderPoints, 0.);
    }

    /// Seeds what the place shows, for a scene drawn with no daemon.
    pub(crate) fn seed(
        &mut self,
        overview: Overview,
        usage: Usage,
        computers: Vec<Computer>,
        history: Vec<Run>,
        points: Vec<RestorePoint>,
    ) {
        self.setup.notice(overview.setup.clone());
        self.overview = Some(overview);
        self.usage = Some(usage);
        self.computers = Some(computers);
        self.history = Some(history);
        self.points = Some(points);
    }

    /// Seeds what `place` holds, for a scene.
    pub(crate) fn seed_listing(&mut self, place: Place, listing: Listing) {
        self.listings.insert(place, listing);
    }
}

/// The connection reads and writes go over, or none without one.
fn conn(s: &App) -> Option<(Conn, Out, &tokio::runtime::Runtime)> {
    let live = s.live.as_ref()?;
    Some((live.here_conn()?, live.out.clone(), &live.runtime))
}

/// Whether calls can go out: the app has its link to the daemon, or a test
/// stands in for engram.
pub(crate) fn can_call(s: &App) -> bool {
    #[cfg(test)]
    if Shown::peek(&s.data.backup).calls.is_some() {
        return true;
    }
    s.live
        .as_ref()
        .is_some_and(|live| live.here_conn().is_some())
}

/// Hands `event` to the next poll, as the place's own tasks do.
#[cfg(test)]
pub(crate) fn deliver_for_test(s: &mut App, event: Event) {
    Shown::quiet(&mut s.data.backup).events.push(event);
    s.wake_for_poll();
}

/// Hands an event to the window's thread.
fn deliver(out: &Out, event: Event) {
    out.change(move |data| Shown::quiet(&mut data.backup).events.push(event));
}

/// Sends `request` and turns its answer into an event, on the app's runtime,
/// or at once in a test.
fn call(
    s: &mut App,
    request: backup::Request,
    answer: impl FnOnce(Result<Vec<u8>, CallError>) -> Event + Send + 'static,
) {
    call_with(s, request, alfonso_core::wire::call_options(), answer);
}

/// [`call`] waiting as long as `options` say: a write engram asks this
/// computer's check for waits for the person to answer it.
fn call_with(
    s: &mut App,
    (op, params): backup::Request,
    options: CallOptions,
    answer: impl FnOnce(Result<Vec<u8>, CallError>) -> Event + Send + 'static,
) {
    #[cfg(test)]
    if let Some(calls) = Shown::peek(&s.data.backup).calls.clone() {
        let event = answer(calls(op, &params));
        Shown::quiet(&mut s.data.backup).events.push(event);
        s.wake_for_poll();
        return;
    }
    let Some((conn, out, runtime)) = conn(s) else {
        return;
    };
    runtime.spawn(async move {
        let result = conn.call(op, &params, options).await;
        deliver(&out, answer(result));
    });
}

/// Sends the arriving read `read`.
fn read_once(s: &mut App, read: Again) {
    match read {
        Again::Usage => read_usage(s),
        Again::Computers => read_computers(s),
        Again::History => read_history(s),
        Again::Points => read_points(s, None),
        // Reads on from what is shown, in `poll`.
        Again::OlderPoints => {}
    }
}

fn read_usage(s: &mut App) {
    Shown::quiet(&mut s.data.backup).again.begin(&Again::Usage);
    call(s, backup::usage(), |result| {
        Event::Usage(backup::answer(result, "storage"))
    });
}

fn read_computers(s: &mut App) {
    Shown::quiet(&mut s.data.backup)
        .again
        .begin(&Again::Computers);
    call(s, backup::computers(), |result| {
        Event::Computers(backup::page(result, "computer"))
    });
}

fn read_history(s: &mut App) {
    Shown::quiet(&mut s.data.backup)
        .again
        .begin(&Again::History);
    call(s, backup::history(None), |result| {
        Event::History(backup::page(result, "run"))
    });
}

fn read_points(s: &mut App, cursor: Option<String>) {
    let held = Shown::quiet(&mut s.data.backup);
    held.points_out = true;
    held.again.begin(match cursor {
        Some(_) => &Again::OlderPoints,
        None => &Again::Points,
    });
    let request = backup::list(cursor.as_deref());
    call(s, request, move |result| {
        Event::Points(cursor, backup::page(result, "restore point"))
    });
}

/// A press on Try again under the restore points: the next page is read now,
/// and the line goes until that fails, too.
pub(crate) fn older_points_again(s: &mut App) {
    if !can_call(s) {
        return;
    }
    Shown::apply(&mut s.data.backup, |held| {
        let shown = held.older_unread();
        held.again.at_once(&Again::OlderPoints);
        shown
    });
    let held = Shown::peek(&s.data.backup);
    if !held.points_out
        && let Some(next) = held.points_next.clone()
    {
        read_points(s, Some(next));
    }
}

/// What `place` holds opens in a window. A page of it that couldn't be read
/// is asked for again.
pub(crate) fn opens(s: &mut App, place: &Place) {
    Shown::apply(&mut s.data.backup, |held| {
        let listing = held.listings.get_mut(place);
        listing.is_some_and(|listing| listing.failure.take().is_some())
    });
}

/// A press on Try again where a page of what `place` holds couldn't be read:
/// that page is read now, and the reason beside the button goes until this
/// read fails, too.
pub(crate) fn listing_again(s: &mut App, place: &Place) {
    if !can_call(s) {
        return;
    }
    let mut failed = false;
    let mut next = None;
    Shown::apply(&mut s.data.backup, |held| {
        if let Some(listing) = held.listings.get_mut(place) {
            failed = listing.failure.take().is_some() && !listing.out;
            if listing.read && !listing.earlier {
                next = listing.next.clone();
            }
        }
        failed
    });
    if failed {
        read_listing(s, place.clone(), next);
    }
}

/// The link to engram is another one: reads that failed go again at once,
/// those whose failure the next poll is still to take included.
pub(super) fn link_changed(data: &mut Data) {
    Shown::quiet(&mut data.backup).link_new = true;
}

/// Reads the next page of what `place` holds, or its first.
fn read_listing(s: &mut App, place: Place, cursor: Option<String>) {
    Shown::quiet(&mut s.data.backup)
        .listings
        .entry(place.clone())
        .or_default()
        .out = true;
    let request = backup::browse(&place, cursor.as_deref());
    call(s, request, move |result| {
        if place.entry.is_none() {
            Event::Entries(place, cursor, backup::page(result, "part"))
        } else {
            Event::Children(place, cursor, backup::page(result, "file"))
        }
    });
}

/// Opens the overview's watch, which stays open until the place leaves
/// sight. A watch refused or broken is opened again after a growing pause;
/// one that ended cleanly after a moment.
fn open_watch(s: &mut App) {
    #[cfg(test)]
    if let Some(calls) = Shown::peek(&s.data.backup).calls.clone() {
        let (op, params) = backup::overview_watch();
        let event = match calls(op, &params).map_err(backup::failure_of) {
            Ok(bytes) => match backup::body::<Overview>(&bytes, "overview") {
                Ok(overview) => Event::Overview(overview),
                Err(failure) => {
                    Event::OverviewFailed(jobs::read_failure("how backups stand", &failure))
                }
            },
            Err(failure) => {
                Event::OverviewFailed(jobs::read_failure("how backups stand", &failure))
            }
        };
        Shown::quiet(&mut s.data.backup).events.push(event);
        s.wake_for_poll();
        return;
    }
    let Some((conn, out, runtime)) = conn(s) else {
        return;
    };
    let task = runtime.spawn(watch_overview(conn, out));
    Shown::quiet(&mut s.data.backup).watch = Some(task.abort_handle());
}

async fn watch_overview(conn: Conn, out: Out) {
    let mut failures = 0u32;
    loop {
        let (op, params) = backup::overview_watch();
        let ended = match conn.watch(op, &params, SubscribeOptions::default()).await {
            Ok(mut watch) => {
                while let Some(bytes) = watch.next().await {
                    // An event this app can't read is logged and skipped;
                    // the next one says the whole overview again.
                    if let Ok(overview) = backup::body::<Overview>(&bytes, "overview") {
                        failures = 0;
                        deliver(&out, Event::Overview(overview));
                    }
                }
                watch.ended().await
            }
            Err(error) => Err(error),
        };
        let pause = match ended {
            Ok(()) => REOPEN_AFTER,
            Err(error) => {
                let failure = backup::failure_of(error);
                deliver(
                    &out,
                    Event::OverviewFailed(jobs::read_failure("how backups stand", &failure)),
                );
                failures = failures.saturating_add(1);
                retry_wait(failures)
            }
        };
        tokio::time::sleep(pause).await;
    }
}

/// Follows job `id` until it ends, by its watch: the current status first,
/// then each change, the ending last. A watch that ends without the ending
/// opens again; engram saying it doesn't know the job ends the following.
fn follow(s: &mut App, id: String) {
    Shown::quiet(&mut s.data.backup).following = Some(id.clone());
    #[cfg(test)]
    if let Some(calls) = Shown::peek(&s.data.backup).calls.clone() {
        let (op, params) = backup::job_watch(&id);
        let event = match calls(op, &params).map_err(backup::failure_of) {
            Ok(bytes) => match backup::frame(&bytes) {
                Ok(status) => Event::Status(id, status),
                Err(_) => return,
            },
            Err(failure) if failure.code() == Some("unknown_job") => Event::Lost(id),
            Err(_) => return,
        };
        Shown::quiet(&mut s.data.backup).events.push(event);
        s.wake_for_poll();
        return;
    }
    let Some((conn, out, runtime)) = conn(s) else {
        return;
    };
    runtime.spawn(watch_job(conn, out, id));
}

async fn watch_job(conn: Conn, out: Out, id: String) {
    let mut failures = 0u32;
    loop {
        let (op, params) = backup::job_watch(&id);
        let ended = match conn.watch(op, &params, SubscribeOptions::default()).await {
            Ok(mut watch) => {
                while let Some(bytes) = watch.next().await {
                    let Ok(status) = backup::frame(&bytes) else {
                        continue;
                    };
                    failures = 0;
                    let over = status.phase.ended();
                    deliver(&out, Event::Status(id.clone(), status));
                    if over {
                        // engram ends the stream after the ending; how it
                        // ended matters no more.
                        return;
                    }
                }
                watch.ended().await
            }
            Err(error) => Err(error),
        };
        let pause = match ended {
            Ok(()) => REOPEN_AFTER,
            Err(error) => {
                let failure = backup::failure_of(error);
                if failure.code() == Some("unknown_job") {
                    deliver(&out, Event::Lost(id));
                    return;
                }
                failures = failures.saturating_add(1);
                retry_wait(failures)
            }
        };
        tokio::time::sleep(pause).await;
    }
}

/// A key for a new write, or the one kept for the same write after its
/// answer was lost.
fn key_for(held: Option<&Writing>, action: Action, about: &str) -> String {
    held.filter(|writing| {
        writing.action == action && writing.about == about && writing.failure.is_some()
    })
    .map_or_else(outbox::new_id, |writing| writing.key.clone())
}

/// Sends a pause or resume. The caller has let the person's press through
/// the input gate.
pub(crate) fn toggle(s: &mut App, action: Action) {
    let held = Shown::peek(&s.data.backup);
    if held.toggle.as_ref().is_some_and(|writing| writing.out) {
        return;
    }
    let key = key_for(held.toggle.as_ref(), action, "backups");
    s.data.backup.toggle = Some(Writing {
        action,
        key: key.clone(),
        about: "backups".into(),
        out: true,
        failure: None,
    });
    let request = match action {
        Action::Resume => backup::resume(&key),
        _ => backup::pause(&key),
    };
    call(s, request, move |result| {
        let result = match action {
            Action::Resume => backup::answer::<ResumeAnswer>(result, "resume").map(drop),
            _ => backup::answer::<PauseAnswer>(result, "pause").map(drop),
        };
        Event::Toggled(action, key, result)
    });
}

/// Starts `restore` of the part, file or folder called `name`. The caller
/// has let the person's press on the dialog's Restore… through the input
/// gate. engram asks for the computer's check before it answers, so the
/// start waits for the person as long as engram asks callers to. Returns the
/// request key it went out under, or none while another start is out.
pub(crate) fn start_restore(s: &mut App, restore: Restore, name: String) -> Option<String> {
    let held = Shown::peek(&s.data.backup);
    if held.start.as_ref().is_some_and(|writing| writing.out) {
        return None;
    }
    let about = restore.operation().target + "/" + &restore.target;
    let key = key_for(held.start.as_ref(), Action::Restore, &about);
    s.data.backup.start = Some(Writing {
        action: Action::Restore,
        key: key.clone(),
        about,
        out: true,
        failure: None,
    });
    let request = restore.start(&key);
    let sent = key.clone();
    call_with(s, request, checked_options(), move |result| {
        Event::Started(restore, name, key, backup::answer(result, "restore start"))
    });
    Some(sent)
}

/// Asks engram to stop the job followed. The caller has let the person's
/// press on Cancel through the input gate.
pub(crate) fn cancel(s: &mut App) {
    let held = Shown::peek(&s.data.backup);
    let Some(job) = held.job.as_ref().filter(|job| !job.ended()) else {
        return;
    };
    if held.cancel.as_ref().is_some_and(|writing| writing.out) {
        return;
    }
    let (id, kind) = (job.id.clone(), job.kind);
    let key = key_for(held.cancel.as_ref(), Action::Cancel, &id);
    s.data.backup.cancel = Some(Writing {
        action: Action::Cancel,
        key: key.clone(),
        about: id.clone(),
        out: true,
        failure: None,
    });
    call(s, kind.cancel(&id, &key), move |result| {
        Event::Cancelled(id, key, backup::answer(result, "job status"))
    });
}

/// Puts the ended job's line away.
pub(crate) fn dismiss(s: &mut App) {
    if s.data.backup.job.as_ref().is_some_and(Job::ended) {
        let held = &mut s.data.backup;
        held.job = None;
        held.cancel = None;
    }
}

/// Starts following job `id` of `kind`, unless it is the one followed.
fn take_job(
    held: &mut Held,
    id: String,
    kind: JobKind,
    name: Option<String>,
    folder: Option<String>,
) -> bool {
    if held.job.as_ref().is_some_and(|job| job.id == id) {
        return false;
    }
    held.job = Some(Job::new(id, kind, name, folder));
    held.cancel = None;
    true
}

/// Applies what arrived; true when what a window draws changed. Each value
/// is written only when it differs from the one held.
fn arrivals(s: &mut App, now: f64) -> bool {
    let at = crate::gate::now(s);
    let events = std::mem::take(&mut Shown::quiet(&mut s.data.backup).events);
    let mut changed = false;
    // A finished backup or changed storage makes the lists stale: they are
    // read again once, after this batch.
    let mut stale = false;
    let mut follow_job = None;
    let mut limit_set = false;
    let mut reread = false;
    let mut removal_answered = false;
    let on_before = setup::turned_on(Shown::peek(&s.data.backup));
    for event in events {
        let held = Shown::quiet(&mut s.data.backup);
        reread |= recovery::answers_move(held, &event);
        removal_answered |= removal::answers(held, &event);
        match writes::seen(held, &event) {
            Some(writes::Seen::Deleted) => stale = true,
            Some(writes::Seen::Limited) => limit_set = true,
            Some(writes::Seen::Job(id)) => follow_job = Some(id),
            None => {}
        }
        if let Event::Overview(overview) = &event {
            stale |= held.overview.as_ref().is_some_and(|was| {
                was.last_backup_at != overview.last_backup_at
                    || was.used_bytes != overview.used_bytes
            });
        }
        if let Event::Started(_, _, _, Ok(started)) = &event {
            follow_job = Some(started.job_id.clone());
        }
        if let Event::Started(_, _, _, Err(Failure::Refused(refusal))) = &event
            && refusal.code == "busy"
            && let Some(id) = refusal.job_id()
            && held.job.as_ref().is_none_or(|job| job.id != id)
        {
            follow_job = Some(id.to_owned());
        }
        let cannot_ask = match &event {
            Event::Toggled(_, _, Err(failure))
            | Event::Started(_, _, _, Err(failure))
            | Event::Cancelled(_, _, Err(failure))
            | Event::Deleted(_, Err(failure))
            | Event::Exported(_, _, Err(failure))
            | Event::Limited(_, Err(failure))
            | Event::Moved(_, Err(failure))
            | Event::Removed(_, Err(failure)) => jobs::cannot_ask(failure),
            _ => false,
        };
        let prompt = s.data.operator_prompt_after_refusal(cannot_ask).cloned();
        if cannot_ask {
            s.wake_for_poll();
        }
        Shown::apply(&mut s.data.backup, |held| {
            let unread = held.older_unread();
            held.note_read(&event, now);
            let differs = apply(held, event, prompt.as_ref(), at) | (held.older_unread() != unread);
            changed |= differs;
            differs
        });
    }
    if std::mem::take(&mut Shown::quiet(&mut s.data.backup).link_new) {
        Shown::apply(&mut s.data.backup, |held| {
            let unread = held.older_unread();
            held.again.all_at_once();
            changed |= unread;
            unread
        });
    }
    if let Some(id) = follow_job
        && s.data.backup.following.as_deref() != Some(id.as_str())
    {
        follow(s, id);
    }
    // Backup was turned on somewhere while the app looked: what was read
    // before knows nothing of that computer's backups.
    stale |= setup::turned_on(Shown::peek(&s.data.backup)) > on_before;
    // The restore points changed under a deletion's preview: it is read
    // again, and the box shows the new one.
    writes::after(s);
    setup::read_owed(s);
    if reread || removal_answered {
        recovery::read_overview(s);
    }
    if removal_answered && !(stale && s.data.backup.visible) {
        read_computers(s);
    }
    if stale && s.data.backup.visible {
        read_usage(s);
        read_computers(s);
        read_history(s);
        read_points(s, None);
    } else if limit_set && s.data.backup.visible {
        read_usage(s);
    }
    changed
}

/// Replaces `held` with `value` when it differs; true when it did.
fn replace<T: PartialEq>(held: &mut Option<T>, value: T) -> bool {
    if held.as_ref() == Some(&value) {
        return false;
    }
    *held = Some(value);
    true
}

/// Applies one event to `held`; true when what a window draws changed.
fn apply(
    held: &mut Held,
    event: Event,
    prompt: Option<&alfonso_core::wire::settings::lifecycle::OperatorPrompt>,
    now: Instant,
) -> bool {
    match event {
        Event::Overview(overview) => {
            let cleared = held.overview_failure.take().is_some();
            let setup = overview.setup.clone().filter(|_| offered());
            let turned = held.setup.notice_at(setup, now);
            replace(&mut held.overview, overview) || cleared || turned
        }
        Event::OverviewFailed(words) => {
            // The last overview stays: the watch opens again.
            held.overview.is_none() && replace(&mut held.overview_failure, words)
        }
        // A failed read keeps what an earlier one said, and is in the log.
        Event::Usage(Ok(usage)) => replace(&mut held.usage, usage),
        Event::Computers(Ok(page)) => replace(&mut held.computers, page.items),
        Event::History(Ok(page)) => replace(&mut held.history, page.items),
        Event::Usage(Err(_)) | Event::Computers(Err(_)) | Event::History(Err(_)) => false,
        Event::Points(cursor, result) => {
            held.points_out = false;
            match result {
                Ok(page) => {
                    held.points_whole = page.next.is_none();
                    held.points_next = page.next;
                    held.points_failure = None;
                    let mut points = match cursor {
                        Some(_) => held.points.clone().unwrap_or_default(),
                        None => Vec::new(),
                    };
                    points.extend(page.items);
                    replace(&mut held.points, points)
                }
                Err(failure) => {
                    // A list that changed under its cursor is read from the
                    // top on the next visit.
                    if failure.code() == Some("invalid_cursor") {
                        held.points_next = None;
                    }
                    held.points.is_none()
                        && replace(
                            &mut held.points_failure,
                            jobs::read_failure("the restore points", &failure),
                        )
                }
            }
        }
        Event::Entries(place, cursor, result) => {
            let listing = held.listings.entry(place).or_default();
            listed(listing, cursor, result, |listing| &mut listing.entries)
        }
        Event::Children(place, cursor, result) => {
            let listing = held.listings.entry(place).or_default();
            listed(listing, cursor, result, |listing| &mut listing.children)
        }
        Event::Toggled(action, key, result) => {
            let Some(writing) = held.toggle.as_mut().filter(|writing| writing.key == key) else {
                return false;
            };
            writing.out = false;
            match result {
                // The watch brings the new state; the button follows it.
                Ok(()) => held.toggle = None,
                Err(failure) => {
                    if !failure.may_have_landed() {
                        // A refusal recorded nothing: the next press is a
                        // new attempt under a new key.
                        writing.key = outbox::new_id();
                    }
                    writing.failure = Some(jobs::with_prompt(
                        jobs::failure(action, &failure),
                        &failure,
                        prompt,
                    ));
                }
            }
            true
        }
        Event::Started(restore, name, key, result) => {
            let Some(writing) = held.start.as_mut().filter(|writing| writing.key == key) else {
                return false;
            };
            writing.out = false;
            match result {
                Ok(started) => {
                    held.start = None;
                    held.went_through = Some(key);
                    take_job(
                        held,
                        started.job_id,
                        JobKind::Restore,
                        Some(name),
                        Some(restore.target),
                    );
                }
                Err(failure) => {
                    if !failure.may_have_landed() {
                        writing.key = outbox::new_id();
                    }
                    writing.failure = Some(jobs::with_prompt(
                        jobs::failure(Action::Restore, &failure),
                        &failure,
                        prompt,
                    ));
                    // Another job holds the run slot: the place follows it.
                    if let Some(refusal) = failure.refusal()
                        && let Some(id) = refusal.job_id()
                    {
                        take_job(held, id.to_owned(), refusal.busy_kind(), None, None);
                    }
                }
            }
            true
        }
        Event::Status(id, status) => held
            .job
            .as_mut()
            .filter(|job| job.id == id)
            .is_some_and(|job| job.apply(status)),
        Event::Lost(id) => held
            .job
            .as_mut()
            .filter(|job| job.id == id)
            .is_some_and(Job::lose),
        Event::Cancelled(id, key, result) => {
            let Some(writing) = held.cancel.as_mut().filter(|writing| writing.key == key) else {
                return false;
            };
            writing.out = false;
            match result {
                Ok(status) => {
                    held.cancel = None;
                    if let Some(job) = held.job.as_mut().filter(|job| job.id == id) {
                        job.cancel_refused = None;
                        job.apply(status);
                    }
                }
                Err(failure) => {
                    if failure.code() == Some("unknown_job")
                        && let Some(job) = held.job.as_mut().filter(|job| job.id == id)
                    {
                        job.lose();
                    }
                    if !failure.may_have_landed() {
                        writing.key = outbox::new_id();
                    }
                    let words = jobs::with_prompt(
                        jobs::failure(Action::Cancel, &failure),
                        &failure,
                        prompt,
                    );
                    writing.failure = Some(words.clone());
                    if let Some(job) = held.job.as_mut().filter(|job| job.id == id) {
                        job.cancel_refused = Some(words);
                    }
                }
            }
            true
        }
        Event::Previewed(key, result) => writes::previewed(held, key, result),
        Event::Deleted(key, result) => writes::deleted(held, key, result, prompt),
        Event::Exported(key, dir, result) => writes::exported(held, key, dir, result, prompt),
        Event::Limited(key, result) => writes::limited(held, key, result, prompt),
        Event::Moved(key, result) => recovery::moved(held, key, result, prompt),
        Event::Removed(key, result) => removal::answered(held, key, result, prompt),
        Event::Reread(result) => recovery::reread(held, result),
        Event::Setup(computer, sent, result) => setup::answered(held, computer, sent, result, now),
        Event::SetupRead(computer, read, result) => setup::read(held, computer, read, result, now),
        Event::PeerOverview(computer, number, overview) => {
            setup::peer_overview(held, computer, number, overview, now)
        }
        Event::PeerDeclined(computer, number) => setup::peer_declined(held, &computer, number),
    }
}

/// Adds a page to `listing`; true when what it shows changed.
fn listed<T: PartialEq>(
    listing: &mut Listing,
    cursor: Option<String>,
    result: Result<Page<T>, Failure>,
    rows: impl Fn(&mut Listing) -> &mut Vec<T>,
) -> bool {
    listing.out = false;
    let earlier = cursor.is_none() && std::mem::take(&mut listing.earlier);
    match result {
        // The first page is as it was on the earlier visit, so what was read
        // after it stands as well.
        Ok(page) if earlier && rows(listing).starts_with(&page.items) && page.next.is_some() => {
            false
        }
        Ok(page) => {
            let before = (listing.read, listing.next.clone(), listing.failure.clone());
            if cursor.is_none() {
                rows(listing).clear();
            }
            let added = !page.items.is_empty();
            rows(listing).extend(page.items);
            listing.read = true;
            listing.next = page.next;
            listing.failure = None;
            added || before != (listing.read, listing.next.clone(), listing.failure.clone())
        }
        Err(failure) => {
            let code = failure.code();
            if code == Some("invalid_cursor") {
                // The list changed under its cursor, so only its start leads
                // on. What was read stands until that has come.
                listing.read = false;
                listing.next = None;
            }
            // A first page that was to be read afresh still is.
            listing.earlier = earlier;
            listing.settled =
                matches!(code, Some("browse_path_not_found" | "browse_not_directory"));
            replace(
                &mut listing.failure,
                jobs::read_failure("this restore point", &failure),
            )
        }
    }
}

/// What every window wants of the place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wanted {
    /// Some window shows the place.
    pub visible: bool,
    /// Some window shows the dialog that turns on backup for a paired
    /// computer, which can be over another page.
    pub dialog: bool,
    /// The places inside restore points that windows show, and whether
    /// each wants its next page (its last rows are in sight).
    pub places: Vec<(Place, bool)>,
    /// A window's restore point list has its last rows in sight.
    pub more_points: bool,
}

/// While the 30-second pause after a "no" runs, asks the window for one timer
/// wake at its end and no ticks in between; when a poll finds that pause has
/// ended, marks the backup state written so every pane drawing the card
/// builds again with the button back. True when the pause's active flag
/// changed (so the window draws even before the pane pass).
pub(crate) fn decline_pause_poll(s: &mut App, tx: &mut rune::Tx) -> bool {
    let now = crate::gate::now(s);
    let left = Shown::peek(&s.data.backup).setup.decline_pause_left(now);
    if let Some(left) = left {
        // A hair past the end, so the single timer wake lands after the 30
        // seconds rather than a nanosecond before them. `tx.clock()` and the
        // pause's clock measure the same length of time.
        tx.wake_at(tx.clock() + left.as_secs_f64() + 0.01);
    }
    let active = left.is_some();
    let mut changed = false;
    Shown::apply(&mut s.data.backup, |held| {
        changed = held.decline_paused_shown != active;
        held.decline_paused_shown = active;
        changed
    });
    changed
}

/// Starts the reads the windows want, opens or closes the overview's watch
/// and the job's, and applies what arrived, at `now` on the clock all
/// windows share.
/// Whether a window draws something new, and when a read that failed goes
/// again.
pub(crate) fn poll(s: &mut App, wanted: Wanted, now: f64) -> (bool, Option<f64>) {
    let changed =
        arrivals(s, now) | setup::follow(s, offered() && (wanted.visible || wanted.dialog));
    if !can_call(s) {
        return (changed, None);
    }
    // The job's watch runs whether or not the place is in sight, until the
    // job ends.
    if let Some(id) = s
        .data
        .backup
        .job
        .as_ref()
        .filter(|job| !job.ended())
        .map(|job| job.id.clone())
        && s.data.backup.following.as_deref() != Some(id.as_str())
    {
        follow(s, id);
    }
    let held = Shown::quiet(&mut s.data.backup);
    let arriving = wanted.visible && !held.visible;
    if held.visible != wanted.visible {
        held.visible = wanted.visible;
        if !wanted.visible {
            // Leaving the place closes the watch. What the restore points
            // held is read afresh on the next visit, and stands until then
            // wherever it is still open.
            if let Some(watch) = held.watch.take() {
                watch.abort();
            }
            held.listings.retain(|_, listing| listing.read);
            for listing in held.listings.values_mut() {
                listing.earlier = true;
                listing.failure = None;
            }
            held.again.clear();
            // A preview read now is stale by the next visit; a deletion
            // already sent waits for its answer.
            if held
                .delete
                .as_ref()
                .is_some_and(|deleting| !deleting.sending())
            {
                held.delete = None;
            }
        }
    }
    if !wanted.visible {
        return (changed, None);
    }
    if arriving {
        open_watch(s);
        for read in Again::ON_ARRIVING {
            read_once(s, read);
        }
    }
    for read in Again::ON_ARRIVING {
        let held = Shown::peek(&s.data.backup);
        if held.again.is_due(&read, now) && !(read == Again::Points && held.points_out) {
            read_once(s, read);
        }
    }
    let held = &s.data.backup;
    if wanted.more_points
        && !held.points_out
        && held.again.may_ask(&Again::OlderPoints, now)
        && let Some(next) = held.points_next.clone()
    {
        read_points(s, Some(next));
    }
    for (place, more) in wanted.places {
        let listing = s.data.backup.listing(&place);
        let first = listing.is_none_or(|listing| {
            (!listing.read || listing.earlier) && !listing.out && listing.failure.is_none()
        });
        let next = listing
            .filter(|listing| more && !listing.out && listing.failure.is_none())
            .and_then(|listing| listing.next.clone());
        if first {
            read_listing(s, place, None);
        } else if let Some(next) = next {
            read_listing(s, place, Some(next));
        }
    }
    let again = &Shown::peek(&s.data.backup).again;
    let due = Again::ON_ARRIVING
        .iter()
        .chain(wanted.more_points.then_some(&Again::OlderPoints))
        .filter_map(|read| again.pause_ends(read))
        .reduce(f64::min);
    (changed, due)
}

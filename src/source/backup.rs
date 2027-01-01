//! Backup and Restore's (engram's) reads, watches and writes for the Backup &
//! Restore place, shared by every window.
//!
//! - **While the place is in sight** in some window: the overview's watch
//!   (`backup.overview_watch`) is open, and the storage, computers, past
//!   runs and restore points are read once on arriving. A watch event that
//!   says a backup finished or the storage changed reads them again. The
//!   account lists also refresh on a timer: the local watch need not see
//!   another computer's backup. A read that failed goes again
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

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use alfonso_core::panes::backup::attempt::{Call, Read, Standing};
use alfonso_core::panes::backup::jobs::{self, Action, Job};
use alfonso_core::panes::backup::setup::{self as setup_rules, Setup};
use alfonso_core::wire::backup::{
    self, Child, Computer, Entry, Failure, JobKind, Overview, Page, PauseAnswer, Place, Plan,
    QuotaAnswer, Restore, RestorePoint, ResumeAnswer, Run, Started, Status, Usage, checked_options,
};
use alfonso_core::wire::{REOPEN_AFTER, ask_again::AskAgain, conn::Conn, outbox, retry_wait};
use subc_client_rs::{CallError, CallOptions, SubscribeOptions};

pub use recovery::{Moving, read_overview, recovery_move};
pub use removal::{Finishing, finish_removal, under_way as finishing};
#[cfg(any(test, feature = "test-support"))]
pub use setup::notice;
pub use setup::{Peer, Peers, can_reach, setup_press};
pub use writes::{Deleting, delete, export, export_about, preview, set_limit};

use super::{Data, Out};
use crate::shown::Shown;
use crate::state::App;

/// What the service last said of whether this computer can ask the person to
/// verify it's them.
type Prompt<'a> = Option<&'a alfonso_core::wire::settings::lifecycle::OperatorPrompt>;

/// Stands in for engram in a test: answers a request at once.
#[cfg(any(test, feature = "test-support"))]
pub type Calls = std::sync::Arc<
    dyn Fn(alfonso_core::wire::Op, &serde_json::Value) -> Result<Vec<u8>, CallError> + Send + Sync,
>;

/// What a restore point, or a folder in one, holds as far as it was read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listing {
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
pub struct Writing {
    pub action: Action,
    /// The request key a press of the same control sends again under, kept
    /// while engram may have taken it.
    pub key: String,
    /// What the write is about: the restore it starts, the job it cancels.
    pub about: String,
    pub out: bool,
    /// Why it didn't go through.
    pub failure: Option<String>,
    /// It was refused because this computer couldn't ask the person to verify
    /// it's them. The page then offers to set that up.
    pub cannot_ask: bool,
}

impl Writing {
    /// It was refused, or its answer was lost: `first` says so in the app's
    /// own words, which the service's advice in `prompt` follows where this
    /// computer couldn't ask the person.
    fn refuse(&mut self, first: String, failure: &Failure, prompt: Prompt) {
        self.failure = Some(jobs::with_prompt(first, failure, prompt));
        self.cannot_ask = jobs::cannot_ask(failure);
    }

    /// Whether it went through: answered, and not refused.
    pub fn done(&self) -> bool {
        !self.out && self.failure.is_none()
    }
}

pub enum Event {
    Overview(Overview),
    /// The overview's watch ended with a failure, in plain words.
    OverviewFailed(String),
    OverviewDamaged(alfonso_core::wire::DamagedRead),
    SetupOverview(Result<Overview, Failure>),
    Usage(Result<Usage, Failure>),
    Computers(Result<Page<Computer>, Failure>),
    History(Result<Page<Run>, Failure>),
    Points(Option<String>, Result<Page<RestorePoint>, Failure>),
    /// One page of a fresh list that will replace the one in sight together.
    FreshPoints(Result<Page<RestorePoint>, Failure>),
    Entries(Place, Option<String>, Result<Page<Entry>, Failure>),
    Children(Place, Option<String>, Result<Page<Child>, Failure>),
    /// A pause or resume answered.
    Toggled(Action, String, Result<(), Failure>),
    /// A restore's start answered.
    Started(Place, Restore, String, String, Result<Started, Failure>),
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
    Exported(Place, String, String, Result<Started, Failure>),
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
    SetupOverview,
}

impl Again {
    /// What the place reads once on arriving. The overview has its watch.
    const ON_ARRIVING: [Self; 4] = [Self::Usage, Self::Computers, Self::History, Self::Points];
}

/// What the place has read and sent, shared by every window.
#[derive(Default)]
pub struct Held {
    /// First reads of storage use, computers, and recent runs that have
    /// either answered or failed. A retry need not hide the rest of the page.
    side_answered: u8,
    opening_out: u8,
    opening_calls: u8,
    /// How backups stand, as the watch last said; none before it has.
    pub overview: Option<Overview>,
    /// Why the overview can't be shown, while the watch fails.
    pub overview_failure: Option<String>,
    pub overview_damage: Option<alfonso_core::wire::DamagedRead>,
    pub usage: Option<Usage>,
    pub computers: Option<Vec<Computer>>,
    /// The latest computer read failed; the prior list remains for display.
    pub computers_failed: bool,
    /// Whether the visible Computers page already asked for its first list.
    removal_read_asked: bool,
    pub history: Option<Vec<Run>>,
    /// The restore points read so far; none before the first page answered.
    pub points: Option<Vec<RestorePoint>>,
    points_next: Option<String>,
    older_retry: bool,
    /// The points read are the whole list: one that isn't there is gone.
    pub points_whole: bool,
    points_out: bool,
    points_reread: bool,
    fresh_points: Vec<RestorePoint>,
    /// Points engram refused because the manifest was replaced. An old dialog
    /// or box cannot send another write while the new list is on its way.
    pub changed_points: HashSet<Place>,
    /// The reads that failed, and when each goes again, on the clock all
    /// windows share.
    again: AskAgain<Again, f64>,
    /// The overview's watch failed since it last answered.
    overview_lost: bool,
    /// The link to engram was replaced since the last poll.
    link_new: bool,
    /// Why the restore points couldn't be read, while none were.
    pub points_failure: Option<String>,
    /// That refusal said that this computer isn't in a backup yet, so there
    /// are no restore points to wait for.
    pub not_in_backup: bool,
    /// What each place inside a restore point holds, as read this visit.
    pub listings: HashMap<Place, Listing>,
    /// The restore or export the place follows.
    pub job: Option<Job>,
    /// The pause or resume under way or refused.
    pub toggle: Option<Writing>,
    /// The restore start under way or refused, from the dialog.
    pub start: Option<Writing>,
    /// Keep a lost copy's key even if somebody asks for another target next.
    uncertain_copies: HashMap<(String, String), String>,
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
    /// When the page last started reading the account lists.
    account_lists_at: Option<f64>,
    setup_probe: setup::Probe,
    /// The overview's watch, open while the place is in sight.
    watch: Option<tokio::task::AbortHandle>,
    /// The job whose watch is open.
    following: Option<String>,
    events: Vec<Event>,
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) calls: Option<Calls>,
    #[cfg(any(test, feature = "test-support"))]
    held_reply: Option<(alfonso_core::wire::Op, Option<Event>)>,
}

impl Held {
    pub fn page_ready(&self) -> bool {
        (self.overview.is_some()
            || self.overview_failure.is_some()
            || self.overview_damage.is_some())
            && (self.points.is_some() || self.points_failure.is_some())
            && (self.usage.is_some() || self.side_answered & 1 != 0)
            && (self.computers.is_some() || self.side_answered & 2 != 0)
            && (self.history.is_some() || self.side_answered & 4 != 0)
    }

    pub fn setup_reading(&self) -> bool {
        self.setup_probe.reading()
    }

    pub fn copy_uncertain(&self, restore: &Restore) -> bool {
        restore.copy_contents().is_some_and(|contents| {
            self.uncertain_copies
                .keys()
                .any(|(held, _)| held == &contents)
        })
    }

    /// The listing of `place`, as read so far.
    pub fn listing(&self, place: &Place) -> Option<&Listing> {
        self.listings.get(place)
    }

    /// Whether the restore points go on past those shown, and reading them
    /// failed.
    pub fn older_unread(&self) -> bool {
        self.older_retry
            || (self.points_next.is_some() && self.again.has_failed(&Again::OlderPoints))
    }

    pub fn older_retry_waiting(&self) -> bool {
        self.older_retry
    }

    /// Notes whether the read that `event` answers goes again, and when. A
    /// list that changed under its cursor has none to read on from.
    fn note_read(&mut self, event: &Event, now: f64) {
        let (read, failed) = match event {
            Event::Usage(result) => (Again::Usage, result.is_err()),
            Event::Computers(result) => (Again::Computers, result.is_err()),
            Event::History(result) => (Again::History, result.is_err()),
            Event::Points(None, result) => {
                if result
                    .as_ref()
                    .is_ok_and(|page| self.points_next != page.next)
                {
                    // A different cursor has no failed read to try again.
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
            Event::OverviewFailed(_) | Event::OverviewDamaged(_) => {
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

    /// Puts away what said that this computer couldn't ask the person to
    /// verify it's them; true when something did.
    fn put_away_cannot_ask(&mut self) -> bool {
        let refused = |writing: &mut Writing| writing.cannot_ask;
        let mut changed = self.setup.put_away_could_not_ask();
        for held in [
            &mut self.toggle,
            &mut self.start,
            &mut self.export,
            &mut self.limit,
        ] {
            changed |= held.take_if(refused).is_some();
        }
        if let Some(deleting) = &mut self.delete {
            changed |= deleting.write.take_if(refused).is_some();
        }
        if self.cancel.take_if(refused).is_some() {
            changed = true;
            if let Some(job) = &mut self.job {
                job.cancel_refused = None;
            }
        }
        let moving = |moving: &mut Moving| moving.cannot_ask;
        changed |= self.recovery.take_if(moving).is_some();
        let finishing = |finishing: &mut Finishing| finishing.cannot_ask;
        changed | self.removal.take_if(finishing).is_some()
    }

    /// Seeds a next page of restore points that couldn't be read, for a scene.
    pub fn seed_older_unread(&mut self) {
        self.points_next = Some("next".into());
        self.again.failed(Again::OlderPoints, 0.);
    }

    /// Seeds what the place shows, for a scene drawn with no daemon.
    pub fn seed(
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
    pub fn seed_listing(&mut self, place: Place, listing: Listing) {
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
pub fn can_call(s: &App) -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if Shown::peek(&s.data.backup).calls.is_some() {
        return true;
    }
    s.live
        .as_ref()
        .is_some_and(|live| live.here_conn().is_some())
}

/// Hands `event` to the next poll, as the place's own tasks do.
/// Has `calls` answer in place of the service.
#[cfg(any(test, feature = "test-support"))]
pub fn stand_in(s: &mut App, calls: Calls) {
    Shown::quiet(&mut s.data.backup).calls = Some(calls);
}

#[cfg(any(test, feature = "test-support"))]
pub fn hold_test_reply(s: &mut App, op: alfonso_core::wire::Op) {
    let held = Shown::quiet(&mut s.data.backup);
    assert!(held.calls.is_some());
    assert!(held.held_reply.replace((op, None)).is_none());
}

#[cfg(any(test, feature = "test-support"))]
pub fn release_test_reply(s: &mut App) {
    let held = Shown::quiet(&mut s.data.backup);
    let (_, reply) = held.held_reply.take().expect("a held backup reply");
    held.events
        .push(reply.expect("the backup request was sent"));
    s.wake_for_poll();
}

#[cfg(any(test, feature = "test-support"))]
pub fn deliver_for_test(s: &mut App, event: Event) {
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
    #[cfg(any(test, feature = "test-support"))]
    if let Some(calls) = Shown::peek(&s.data.backup).calls.clone() {
        let event = answer(calls(op, &params));
        let held = Shown::quiet(&mut s.data.backup);
        if let Some((method, reply)) = &mut held.held_reply
            && *method == op
        {
            assert!(reply.replace(event).is_none());
        } else {
            held.events.push(event);
            s.wake_for_poll();
        }
        return;
    }
    let Some((conn, out, runtime)) = conn(s) else {
        return;
    };
    runtime.spawn(async move {
        let options = alfonso_core::wire::operation_options(op, options, None);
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
        Again::OlderPoints | Again::SetupOverview => {}
    }
}

fn read_usage(s: &mut App) {
    let held = Shown::quiet(&mut s.data.backup);
    held.opening_calls |= 1;
    held.again.begin(&Again::Usage);
    call(s, backup::usage(), |result| {
        Event::Usage(backup::answer(result, "storage"))
    });
}

fn read_computers(s: &mut App) {
    let held = Shown::quiet(&mut s.data.backup);
    held.opening_calls |= 2;
    held.again.begin(&Again::Computers);
    call(s, backup::computers(), |result| {
        Event::Computers(backup::page(result, "computer"))
    });
}

/// Reads the shared list once while Computers offers account removal.
pub(crate) fn account_removal_visible(s: &mut App, visible: bool) {
    if !visible {
        Shown::quiet(&mut s.data.backup).removal_read_asked = false;
        return;
    }
    let held = Shown::peek(&s.data.backup);
    if held.removal_read_asked
        || held.computers.is_some()
        || held.opening_calls & 2 != 0
        || !can_call(s)
    {
        return;
    }
    Shown::quiet(&mut s.data.backup).removal_read_asked = true;
    read_computers(s);
}

fn read_history(s: &mut App) {
    let held = Shown::quiet(&mut s.data.backup);
    held.opening_calls |= 4;
    held.again.begin(&Again::History);
    call(s, backup::history(None), |result| {
        Event::History(backup::page(result, "run"))
    });
}

fn read_points(s: &mut App, cursor: Option<String>) {
    let held = Shown::quiet(&mut s.data.backup);
    held.points_out = true;
    if cursor.is_none() {
        held.points_reread = false;
        held.opening_calls |= 8;
    }
    held.again.begin(match cursor {
        Some(_) => &Again::OlderPoints,
        None => &Again::Points,
    });
    let request = backup::list(cursor.as_deref());
    call(s, request, move |result| {
        Event::Points(cursor, backup::page(result, "restore point"))
    });
}

fn read_fresh_points(s: &mut App, cursor: Option<String>) {
    let held = Shown::quiet(&mut s.data.backup);
    held.points_out = true;
    held.opening_calls |= 8;
    held.again.begin(&Again::Points);
    call(s, backup::list(cursor.as_deref()), |result| {
        Event::FreshPoints(backup::page(result, "restore point"))
    });
}

/// Keeps the old rows until as much of the new list has been read. In
/// particular, the first page of a refresh must not close an older point
/// the person is looking at just because it comes on a later page.
fn fresh_points(
    s: &mut App,
    result: Result<Page<RestorePoint>, Failure>,
    visible: bool,
) -> Option<Event> {
    let held = Shown::quiet(&mut s.data.backup);
    if !visible {
        held.fresh_points.clear();
        held.points_out = false;
        held.opening_calls &= !8;
        return None;
    }
    let mut page = match result {
        Ok(page) => page,
        Err(failure) => {
            held.fresh_points.clear();
            return Some(Event::Points(None, Err(failure)));
        }
    };
    held.fresh_points.append(&mut page.items);
    if let Some(next) = &page.next
        && held.fresh_points.len() < held.points.as_ref().map_or(0, Vec::len)
    {
        read_fresh_points(s, Some(next.clone()));
        return None;
    }
    page.items = std::mem::take(&mut held.fresh_points);
    Some(Event::Points(None, Ok(page)))
}

/// A press on Try again under the restore points reads the next page now.
pub fn older_points_again(s: &mut App) {
    if !can_call(s) {
        return;
    }
    Shown::apply(&mut s.data.backup, |held| {
        let shown = held.older_unread();
        held.older_retry |= shown;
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
pub fn opens(s: &mut App, place: &Place) {
    Shown::apply(&mut s.data.backup, |held| {
        let listing = held.listings.get_mut(place);
        listing.is_some_and(|listing| listing.failure.take().is_some())
    });
}

/// A press on Try again where a page of what `place` holds couldn't be read:
/// that page is read now, and the reason beside the button goes until this
/// read fails, too.
pub fn listing_again(s: &mut App, place: &Place) {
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
            let page = backup::page::<Entry>(result, "part").inspect(|page| {
                for entry in &page.items {
                    entry.check_restore_option(&place);
                }
            });
            Event::Entries(place, cursor, page)
        } else {
            let page = backup::page::<Child>(result, "file").inspect(|page| {
                for child in &page.items {
                    child.check_restore_option(&place);
                }
            });
            Event::Children(place, cursor, page)
        }
    });
}

/// Opens the overview's watch, which stays open until the place leaves
/// sight. A watch refused or broken is opened again after a growing pause;
/// one that ended cleanly after a moment.
fn open_watch(s: &mut App) {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(calls) = Shown::peek(&s.data.backup).calls.clone() {
        let (op, params) = backup::overview_watch();
        let event = match calls(op, &params) {
            Ok(bytes) => match backup::body::<Overview>(&bytes, "overview") {
                Ok(overview) => Event::Overview(overview),
                Err(failure) => {
                    Event::OverviewFailed(jobs::read_failure("how backups stand", &failure))
                }
            },
            Err(error) => overview_failed(error),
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
                    let event = match backup::body::<Overview>(&bytes, "overview") {
                        Ok(overview) => {
                            failures = 0;
                            Event::Overview(overview)
                        }
                        // Keep other backup details visible, but do not use
                        // this copy to vouch for the vault's recovery key.
                        Err(failure) => {
                            Event::OverviewFailed(jobs::read_failure("how backups stand", &failure))
                        }
                    };
                    deliver(&out, event);
                }
                watch.ended().await
            }
            Err(error) => Err(error),
        };
        let pause = match ended {
            Ok(()) => REOPEN_AFTER,
            Err(error) => {
                deliver(&out, overview_failed(error));
                failures = failures.saturating_add(1);
                retry_wait(failures)
            }
        };
        tokio::time::sleep(pause).await;
    }
}

fn overview_failed(error: subc_client_rs::CallError) -> Event {
    if let Some(damage) = alfonso_core::wire::DamagedRead::from_call("engram", &error) {
        return Event::OverviewDamaged(damage);
    }
    Event::OverviewFailed(jobs::read_failure(
        "how backups stand",
        &backup::failure_of(error),
    ))
}

/// Follows job `id` until it ends, by its watch: the current status first,
/// then each change, the ending last. A watch that ends without the ending
/// opens again; engram saying it doesn't know the job ends the following.
fn follow(s: &mut App, id: String) {
    Shown::quiet(&mut s.data.backup).following = Some(id.clone());
    #[cfg(any(test, feature = "test-support"))]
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
pub fn toggle(s: &mut App, action: Action) {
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
        cannot_ask: false,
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
pub fn start_restore(s: &mut App, point: Place, restore: Restore, name: String) -> Option<String> {
    let held = Shown::peek(&s.data.backup);
    if held.start.as_ref().is_some_and(|writing| writing.out) {
        return None;
    }
    let about = restore.retry_identity();
    let key = match restore.copy_contents() {
        Some(contents) => held
            .uncertain_copies
            .get(&(contents, restore.target.clone()))
            .cloned()
            .unwrap_or_else(outbox::new_id),
        None => key_for(held.start.as_ref(), Action::Restore, &about),
    };
    s.data.backup.start = Some(Writing {
        action: Action::Restore,
        key: key.clone(),
        about,
        out: true,
        failure: None,
        cannot_ask: false,
    });
    let request = restore.start(&key);
    let sent = key.clone();
    call_with(s, request, checked_options(), move |result| {
        Event::Started(
            point,
            restore,
            name,
            key,
            backup::answer(result, "restore start"),
        )
    });
    Some(sent)
}

/// Asks engram to stop the job followed. The caller has let the person's
/// press on Cancel through the input gate.
pub fn cancel(s: &mut App) {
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
        cannot_ask: false,
    });
    call(s, kind.cancel(&id, &key), move |result| {
        Event::Cancelled(id, key, backup::answer(result, "job status"))
    });
}

/// Puts away every refusal that said this computer couldn't ask the person to
/// verify it's them, now that it can. Nothing is sent again: each control
/// stands as before its press. True when there was one.
pub fn put_away_cannot_ask(s: &mut App) -> bool {
    let mut changed = false;
    Shown::apply(&mut s.data.backup, |held| {
        changed = held.put_away_cannot_ask();
        changed
    });
    changed
}

/// Puts the ended job's line away.
pub fn dismiss(s: &mut App) {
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
fn arrivals(s: &mut App, now: f64, visible: bool) -> bool {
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
        let event = match event {
            Event::FreshPoints(result) => {
                let Some(event) = fresh_points(s, result, visible) else {
                    continue;
                };
                event
            }
            Event::SetupOverview(result) => {
                let Some(overview) =
                    setup::probe_reply(Shown::quiet(&mut s.data.backup), result, now)
                else {
                    continue;
                };
                Event::Overview(overview)
            }
            event => event,
        };
        let opening = match &event {
            Event::Usage(_) => 1,
            Event::Computers(_) => 2,
            Event::History(_) => 4,
            Event::Points(None, _) => 8,
            Event::Reread(_) => 16,
            _ => 0,
        };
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
            held.setup_probe.watch_answered();
            stale |= held.overview.as_ref().is_some_and(|was| {
                was.last_backup_at != overview.last_backup_at
                    || was.used_bytes != overview.used_bytes
            });
        }
        if let Event::Started(_, _, _, _, Ok(started)) = &event {
            follow_job = Some(started.job_id.clone());
        }
        if let Event::Started(_, _, _, _, Err(Failure::Refused(refusal))) = &event
            && refusal.code == "busy"
            && let Some(id) = refusal.job_id()
            && held.job.as_ref().is_none_or(|job| job.id != id)
        {
            follow_job = Some(id.to_owned());
        }
        let cannot_ask = match &event {
            Event::Toggled(_, _, Err(failure))
            | Event::Started(_, _, _, _, Err(failure))
            | Event::Cancelled(_, _, Err(failure))
            | Event::Deleted(_, Err(failure))
            | Event::Exported(_, _, _, Err(failure))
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
            let ready = held.page_ready();
            held.side_answered |= opening & 7;
            held.note_read(&event, now);
            let answered_older = matches!(event, Event::Points(Some(_), _));
            let applied = apply(held, event, prompt.as_ref(), at);
            let retry_ended = (answered_older || held.points_next.is_none())
                && std::mem::take(&mut held.older_retry);
            let differs = applied
                | (held.older_unread() != unread)
                | (held.page_ready() != ready)
                | retry_ended;
            changed |= differs;
            differs
        });
        let held = Shown::quiet(&mut s.data.backup);
        let was_out = held.opening_out != 0;
        held.opening_calls &= !opening;
        held.opening_out &= !opening;
        let whole = opening_reads(held) == 0;
        if whole || (was_out && held.opening_out == 0) {
            s.data
                .first_reads
                .answered(super::first_reads::Place::Backup, whole);
        }
    }
    if std::mem::take(&mut Shown::quiet(&mut s.data.backup).link_new) {
        Shown::apply(&mut s.data.backup, |held| {
            held.opening_out = 0;
            held.opening_calls = 0;
            let unread = held.older_unread();
            held.older_retry = false;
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
    if removal_answered && !(stale && visible) {
        read_computers(s);
    }
    if stale && visible {
        read_usage(s);
        read_computers(s);
        read_history(s);
        Shown::quiet(&mut s.data.backup).points_reread = true;
    } else if limit_set && visible {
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

/// Backup and Restore can still answer while its own database is damaged, and
/// says so in the overview. The page then shows what it shows for such an
/// answer that was refused: the sentence, and the way to the doctor. True
/// when that changed.
fn take_damage(held: &mut Held, overview: &Overview) -> bool {
    let damage = overview.code.as_deref().and_then(|code| {
        let sentence = overview.sentence.as_deref().unwrap_or_default();
        alfonso_core::wire::DamagedRead::from_refusal("engram", code, sentence)
    });
    let changed = held.overview_damage != damage;
    held.overview_damage = damage;
    changed
}

/// Applies one event to `held`; true when what a window draws changed.
fn apply(held: &mut Held, event: Event, prompt: Prompt, now: Instant) -> bool {
    match event {
        Event::Overview(overview) => {
            let cleared = held.overview_failure.take().is_some();
            let healed = take_damage(held, &overview);
            let setup = setup_rules::shown(overview.setup.clone());
            let turned = held.setup.notice_at(setup, now);
            replace(&mut held.overview, overview) || cleared || healed || turned
        }
        Event::OverviewFailed(words) => {
            // The last overview stays: the watch opens again.
            let cleared = held.overview_damage.take().is_some();
            replace(&mut held.overview_failure, words) || cleared
        }
        Event::OverviewDamaged(damage) => {
            held.overview_failure = None;
            replace(&mut held.overview_damage, damage)
        }
        // A failed read keeps what an earlier one said, and is in the log.
        Event::Usage(Ok(usage)) => replace(&mut held.usage, usage),
        Event::Computers(Ok(page)) => {
            let failed = std::mem::replace(&mut held.computers_failed, false);
            replace(&mut held.computers, page.items) || failed
        }
        Event::History(Ok(page)) => replace(&mut held.history, page.items),
        Event::Computers(Err(_)) => !std::mem::replace(&mut held.computers_failed, true),
        Event::Usage(Err(_)) | Event::History(Err(_)) => false,
        Event::Points(cursor, result) => {
            held.points_out = false;
            match result {
                Ok(page) => {
                    held.points_whole = page.next.is_none();
                    held.points_next = page.next;
                    held.points_failure = None;
                    held.not_in_backup = false;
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
                    let outside = failure.code() == Some("not_enrolled");
                    held.points.is_none()
                        && (replace(
                            &mut held.points_failure,
                            jobs::read_failure("the restore points", &failure),
                        ) | (std::mem::replace(&mut held.not_in_backup, outside) != outside))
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
                    writing.refuse(jobs::failure(action, &failure), &failure, prompt);
                }
            }
            true
        }
        Event::Started(point, restore, name, key, result) => {
            let Some(writing) = held.start.as_mut().filter(|writing| writing.key == key) else {
                return false;
            };
            writing.out = false;
            if let Some(contents) = restore.copy_contents() {
                let identity = (contents, restore.target.clone());
                if result
                    .as_ref()
                    .is_err_and(|failure| failure.may_have_landed())
                {
                    held.uncertain_copies.insert(identity, key.clone());
                } else if result.is_ok() {
                    held.uncertain_copies.remove(&identity);
                }
            }
            match result {
                Ok(started) => {
                    held.start = None;
                    held.went_through = Some(key);
                    let copy = restore.copy_contents().is_some();
                    take_job(
                        held,
                        started.job_id,
                        JobKind::Restore,
                        Some(name),
                        Some(restore.target),
                    );
                    if let Some(job) = held.job.as_mut().filter(|_| copy) {
                        job.copy = true;
                    }
                }
                Err(failure) => {
                    if failure.code() == Some("restore_point_changed") {
                        held.changed_points.insert(point);
                        held.points_reread = true;
                    }
                    if !failure.may_have_landed() {
                        writing.key = outbox::new_id();
                    }
                    writing.refuse(jobs::failure(Action::Restore, &failure), &failure, prompt);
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
                    writing.refuse(jobs::failure(Action::Cancel, &failure), &failure, prompt);
                    if let Some(job) = held.job.as_mut().filter(|job| job.id == id) {
                        job.cancel_refused.clone_from(&writing.failure);
                    }
                }
            }
            true
        }
        Event::Previewed(key, result) => writes::previewed(held, key, result),
        Event::Deleted(key, result) => writes::deleted(held, key, result, prompt),
        Event::Exported(point, key, dir, result) => {
            writes::exported(held, point, key, dir, result, prompt)
        }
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
        Event::FreshPoints(_) => unreachable!("fresh pages are combined before they are applied"),
        Event::SetupOverview(_) => unreachable!("the setup probe handles its own answer"),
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
pub struct Wanted {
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
pub fn decline_pause_poll(s: &mut App, tx: &mut rune::Tx) -> bool {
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
pub fn poll(s: &mut App, wanted: Wanted, now: f64) -> (bool, Option<f64>) {
    let mut changed =
        arrivals(s, now, wanted.visible) | setup::follow(s, wanted.visible || wanted.dialog);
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
        read_opening(s);
        return (changed, None);
    }
    if arriving {
        open_watch(s);
        for (index, read) in Again::ON_ARRIVING.into_iter().enumerate() {
            let held = Shown::peek(&s.data.backup);
            if held.opening_calls & (1 << index) == 0 && !(read == Again::Points && held.points_out)
            {
                read_once(s, read);
            }
        }
        Shown::quiet(&mut s.data.backup).account_lists_at = Some(now);
    }
    let (setup_changed, setup_due) = setup::probe(s, now);
    changed |= setup_changed;
    if s.data.backup.points_reread && !s.data.backup.points_out {
        read_points(s, None);
    }
    for read in Again::ON_ARRIVING {
        let held = Shown::peek(&s.data.backup);
        if held.again.is_due(&read, now) && !(read == Again::Points && held.points_out) {
            read_once(s, read);
        }
    }
    read_opening(s);
    let account_due = refresh_account_lists(s, now);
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
        .chain(account_due)
        .chain(setup_due)
        .reduce(f64::min);
    (changed, due)
}

/// The account's computer and restore point lists have no watch. Refresh
/// them sooner while a backup could be about to appear, without interrupting
/// an outstanding read or bypassing the pause after a failure.
fn refresh_account_lists(s: &mut App, now: f64) -> Option<f64> {
    let held = Shown::peek(&s.data.backup);
    let expected = held.overview.as_ref().is_some_and(backup_expected)
        || setup::peer_backup_expected(held)
        || held.computers.iter().flatten().any(|computer| {
            !computer.this_computer
                && !computer.only_points_left()
                && computer.last_backup_at.is_none()
        });
    let interval = if expected { 10. } else { 60. };
    let due = held.account_lists_at? + interval;
    if now < due {
        return Some(due);
    }
    let computers = held.opening_calls & 2 == 0 && held.again.may_ask(&Again::Computers, now);
    let points = !held.points_out && held.again.may_ask(&Again::Points, now);
    if computers {
        read_computers(s);
    }
    if points {
        read_fresh_points(s, None);
    }
    Shown::quiet(&mut s.data.backup).account_lists_at = Some(now);
    Some(now + interval)
}

fn backup_expected(overview: &Overview) -> bool {
    use backup::setup::State;
    overview.running.is_some()
        || overview.state == backup::State::BackingUp
        || overview.setup.as_ref().is_some_and(|setup| {
            matches!(setup.state, State::WaitingForPerson | State::SettingUp)
                || (setup.state == State::On
                    && overview.paused.is_none()
                    && overview.last_backup_at.is_none())
        })
}

/// Bits for the opening reads not yet answered. Keep the answers that did
/// arrive so a retry only asks for the missing ones.
fn opening_reads(held: &Held) -> u8 {
    u8::from(held.usage.is_none())
        | (u8::from(held.computers.is_none()) << 1)
        | (u8::from(held.history.is_none()) << 2)
        | (u8::from(held.points.is_none()) << 3)
        | (u8::from(held.overview.is_none()) << 4)
}

fn read_opening(s: &mut App) {
    use super::first_reads::Place::Backup;
    if !s.data.first_reads.needs_call(Backup) {
        return;
    }
    let held = Shown::quiet(&mut s.data.backup);
    let missing = opening_reads(held);
    if missing == 0 {
        s.data.first_reads.answered(Backup, true);
        return;
    }
    held.opening_out = missing;
    let send = missing & !held.opening_calls;
    s.data.first_reads.asked(Backup);
    for (index, read) in Again::ON_ARRIVING.into_iter().enumerate() {
        if send & (1 << index) != 0 {
            read_once(s, read);
        }
    }
    if missing & 16 != 0 {
        recovery::read_overview(s);
    }
}

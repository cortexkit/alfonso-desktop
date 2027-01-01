//! Settings' Computer permissions page: when it reads, the watch for the
//! programs that wait for a permission, and the press on one permission.
//!
//! The page reads when a window comes to it, when the person comes back to
//! a window that shows it, and on Check again, and by itself while a question
//! is unanswered or its last check found nothing to list. It also reads once
//! when Settings comes into sight, so the page is whole when the person gets there. The
//! last states stay until the next ones are in, also while the page is
//! closed: a page that starts empty each time moves under the pointer. Only
//! the list of what needs a permission is read when the command list comes
//! into sight, and when a hint appears, since the page is listed only while
//! there is one.
//!
//! Only macOS keeps such permissions, so on any other system the app asks
//! nothing here. A check only reads. A press can ask macOS to show its own
//! question, or open System Settings; Alfonso never gives the permission.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::panes::settings::computer_permissions::{self as rules, Hints, Presses};
use alfonso_core::wire::Link;
use alfonso_core::wire::ask_again::AskAgain;
use alfonso_core::wire::permission_setup::{
    self as wire, Feed, Gone, NoFile, Reading, VerifiedFile, VerifiedRow,
};
use rune::Tx;
use subc_client_rs::SubcConsumer;

use super::Data;
use crate::dialog::persona_config::mail_access;
use crate::instance::Run;
use crate::panes::settings::computer_permissions as page;
use crate::shown::Shown;
use crate::state::{App, WindowId};

mod request;
pub(crate) use request::press_request;

#[cfg(test)]
pub(crate) mod tests;

/// What the page and the hint are drawn from.
#[derive(Default)]
pub(crate) struct Held {
    /// What was last read, or why there is nothing. None before the first
    /// answer.
    found: Option<Result<Reading, Gone>>,
    /// What the last conclusive inventory said about a Settings list entry.
    listed: Option<bool>,
    /// Whether the list has been empty for so long that waiting won't fill it.
    still_empty: bool,
    /// Whether a check is on its way. The last states stay meanwhile.
    pub(crate) checking: bool,
    check_feedback: crate::ui::action::Waiting,
    presses: Presses,
    /// Whether a press waits for its answer.
    waiting: bool,
    /// Connection the drawn request button belongs to.
    pub(crate) request_epoch: Option<u64>,
    pub(crate) hints: Hints,
    /// This Mac's macOS, by whose names the page calls the permissions.
    macos: (i64, i64),
}

impl Held {
    pub(crate) fn guide(
        &self,
        feature: subc_client_rs::PermissionSetupFeature,
        permission: subc_client_rs::PermissionSetupPermission,
    ) -> alfonso_core::permission_card::Guide {
        alfonso_core::permission_card::Guide::for_row(feature, permission, self.macos)
    }

    pub(crate) fn separate_folders(&self) -> bool {
        alfonso_core::permission_card::Guide::separate_folders(self.macos)
    }

    /// Simulated windows have no host version of System Settings.
    pub(crate) fn show_version(&mut self, version: (i64, i64)) {
        self.macos = version;
    }

    /// The page's rows, or why it has none. None before the first answer.
    pub(crate) fn rows(&self) -> Option<Result<Vec<rules::Row>, Gone>> {
        Some(match self.found.as_ref()? {
            Ok(reading) => Ok(rules::rows(reading, &self.presses, self.macos)),
            Err(why) => Err(*why),
        })
    }

    /// Whether there is anything that needs a permission.
    pub(crate) fn listed(&self) -> bool {
        self.listed == Some(true)
    }

    pub(crate) fn listing_answered(&self) -> bool {
        self.listed.is_some()
    }

    /// Whether a check has said what macOS allows.
    pub(crate) fn was_checked(&self) -> bool {
        matches!(&self.found, Some(Ok(reading)) if reading.was_checked())
    }

    /// Whether Check again can do something now.
    pub(crate) fn can_check(&self) -> bool {
        !self.checking && !self.check_feedback.busy() && !self.has_no_link()
    }

    pub(crate) fn check_feedback(&self) -> crate::ui::action::Waiting {
        self.check_feedback
    }

    /// Whether the page has no rows because the link is down.
    pub(crate) fn has_no_link(&self) -> bool {
        self.found == Some(Err(Gone::NoLink))
    }

    /// Whether a press waits for its answer. Until it comes, no other goes.
    pub(crate) fn press_waits(&self) -> bool {
        self.waiting
    }

    /// Whether the page offers the doctor: the list stayed empty for longer
    /// than any restart takes.
    pub(crate) fn still_empty(&self) -> bool {
        self.still_empty && self.found == Some(Err(Gone::Empty))
    }

    /// The same for a scene.
    pub(crate) fn hold_still_empty(&mut self) {
        self.still_empty = true;
    }

    /// Stands in for a check's answer and this Mac's system in a scene or a
    /// test, which have neither.
    pub(crate) fn hold(&mut self, found: Result<Reading, Gone>, macos: i64) {
        self.remember_listing(&found);
        self.found = Some(found);
        self.macos = (macos, 0);
    }

    fn remember_listing(&mut self, found: &Result<Reading, Gone>) -> bool {
        let listed = match found {
            Ok(_) => true,
            Err(Gone::Empty | Gone::TooOld) => false,
            Err(Gone::NoLink | Gone::Unreadable) => return false,
        };
        self.listed.replace(listed) != Some(listed)
    }

    /// Stands in for a press on `feature`'s first permission that got no
    /// file, in a scene.
    pub(crate) fn hold_failed_press(&mut self, feature: rules::Feature) {
        let rows = self.rows().and_then(Result::ok).into_iter().flatten();
        self.presses.failed = rows
            .filter(|row| row.feature == feature)
            .flat_map(|row| row.lines)
            .find_map(|line| line.press);
    }

    /// What a picture shows for a version of the module that takes requests.
    pub(crate) fn show_requests(&mut self) {
        self.presses.may_request = true;
    }

    /// Whether the page still offers `to` on `row`: a press can come from a
    /// button drawn before the last check.
    fn offers(&self, row: &VerifiedRow, to: To) -> bool {
        self.rows()
            .and_then(Result::ok)
            .into_iter()
            .flatten()
            .any(|held| match to {
                To::Settings => held
                    .lines
                    .iter()
                    .any(|line| line.press.as_ref() == Some(row)),
                To::Finder => held.finder.is_some_and(|finder| finder.press == *row),
            })
    }

    fn offers_request(&self, row: &VerifiedRow) -> bool {
        self.rows()
            .and_then(Result::ok)
            .into_iter()
            .flatten()
            .flat_map(|held| held.lines)
            .any(|line| line.asks_macos && line.press.as_ref() == Some(row))
    }

    /// Whether the last press on `row`'s permission did nothing.
    pub(crate) fn press_failed(&self, row: &VerifiedRow) -> bool {
        self.presses.failed.as_ref() == Some(row)
    }

    fn contains(&self, row: &VerifiedRow) -> bool {
        matches!(&self.found, Some(Ok(reading)) if reading.contains(row))
    }
}

/// Where a press on a permission leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum To {
    /// Its list in System Settings, with the card beside it.
    Settings,
    /// The program's file in its folder.
    Finder,
}

/// What each window showed when it was last looked at.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Sight {
    settings: bool,
    /// The command list has a row for the page.
    commands: bool,
    page: bool,
    mail: bool,
    active: bool,
}

/// One call, as it is sent and as a test sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    /// What needs a permission, without its state.
    List(u64),
    /// The whole check.
    Check(u64),
    /// The program's file for one press.
    Resolve(u64, VerifiedRow),
    Request(u64, VerifiedRow),
    /// Reads the answer through the question still held by the service.
    Followup(u64, VerifiedRow),
    /// Shows the file in its folder.
    Reveal(u64, PathBuf),
    /// The watch, on the connection with this number. Only a test keeps it
    /// as a call; the app holds the open watch itself.
    #[cfg(any(test, feature = "test-support"))]
    Watch(u64),
}

/// What a call came back with, by the call's number.
pub(crate) enum Answer {
    Read(u64, Result<Reading, Gone>),
    File(u64, Result<VerifiedFile, NoFile>),
    Requested(u64, wire::RequestAnswer),
    /// Whether the file was shown in its folder.
    Revealed(u64, bool),
}

impl Answer {
    fn serial(&self) -> u64 {
        match self {
            Self::Read(serial, _)
            | Self::File(serial, _)
            | Self::Requested(serial, _)
            | Self::Revealed(serial, _) => *serial,
        }
    }
}

struct Press {
    serial: u64,
    window: WindowId,
    row: VerifiedRow,
    to: To,
    ability: Option<mail_access::Target>,
    /// The request already put the program in macOS's permission list.
    listed: bool,
    began: Option<Instant>,
}

/// The open watch. A test's has no feed; it only stands for one.
struct Watch {
    epoch: u64,
    feed: Option<Feed>,
}

/// The pause before a check that found nothing goes again. The person looks
/// at the page meanwhile, and an empty list costs CortexKit next to nothing.
const EMPTY_AGAIN: Duration = Duration::from_secs(10);

/// [`Reads::retry`].
struct Retry(AskAgain<(), Instant>);

impl Default for Retry {
    fn default() -> Self {
        Self(AskAgain::pausing_at_most(EMPTY_AGAIN))
    }
}

/// When to read and what is on its way. Only the poll and the presses use
/// it.
#[derive(Default)]
pub(crate) struct Reads {
    epoch: Option<u64>,
    /// Numbers only grow, so an answer to an earlier read or press never
    /// matches a later one.
    serial: u64,
    /// The read on its way, and whether it is the whole check.
    reading: Option<(u64, bool)>,
    /// A check was asked for while another read was on its way.
    again: bool,
    /// Whether the page's last check found nothing to list, and when it goes
    /// again. Right after CortexKit starts, its parts are still coming up and
    /// the list is empty, so a page that is open then must not stay so.
    retry: Retry,
    /// Since when every check found the list empty.
    empty_since: Option<Instant>,
    seen: Vec<(WindowId, Sight)>,
    hinted: bool,
    /// What macOS's lists call the installed programs, as the checks learned.
    names: wire::Names,
    press: Option<Press>,
    /// The reader whose row opened the card beside System Settings.
    guided: Option<mail_access::Target>,
    followup: Option<request::Followup>,
    watch: Option<Watch>,
    inbox: Vec<Answer>,
    /// Stands in for the connection in a test: each call is kept here
    /// instead of sent.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) calls: Option<Vec<Call>>,
    /// The system a test stands in for: macOS or another.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) test_macos: Option<bool>,
    /// The number of the test's connection, while it has one.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) test_epoch: Option<u64>,
}

impl Reads {
    /// Whether this system keeps such permissions at all.
    pub(crate) fn on_macos(&self) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(macos) = self.test_macos {
            return macos;
        }
        cfg!(target_os = "macos")
    }

    fn next(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
}

/// Whether the app may ask anything here: it runs on macOS, on live data.
fn asks(s: &App) -> bool {
    let reads = &s.data.permission_setup_reads;
    #[cfg(any(test, feature = "test-support"))]
    if reads.calls.is_some() {
        return reads.on_macos();
    }
    reads.on_macos() && Shown::peek(&s.live).is_some()
}

/// Whether the list of what needs a permission has been read once, or this
/// system never asks for permissions so it never will be. Until then a
/// saved Computer permissions page's place can't be decided.
pub(crate) fn answered(s: &App) -> bool {
    Shown::peek(&s.data.permission_setup).found.is_some()
        || !s.data.permission_setup_reads.on_macos()
}

/// The number of the connection the calls go out on, while there is one.
fn connection(s: &App) -> Option<u64> {
    #[cfg(any(test, feature = "test-support"))]
    if s.data.permission_setup_reads.calls.is_some() {
        return s.data.permission_setup_reads.test_epoch;
    }
    let live = Shown::peek(&s.live).as_ref()?;
    let epoch = live.consumer.get()?.current_epoch();
    let restored = s.data.sign_ins_transport_epoch;
    (epoch != 0 && restored.is_none_or(|seen| seen == epoch)).then_some(epoch)
}

/// Whether a run may open the watch. Subconscious takes an open watch as
/// proof that somebody sees the hint and tells the program so. So only a
/// window the person uses may open it: never one that a script drives or
/// that is drawn for a picture, one that shows sample data, or the second
/// copy of the app that is opened beside the person's own to review it.
fn may_watch(run: Run) -> bool {
    run.desktop(|| ()).is_some() && !run.draws_pictures()
}

/// Each window's poll: follows the connection and what the windows show,
/// takes the answers, and sends what is due. Returns whether anything a
/// draw reads changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    if !asks(s) {
        return false;
    }
    let before = crate::shown::write_stamp();
    if Shown::peek(&s.data.permission_setup).macos == (0, 0)
        && let Some(macos) = macos_version()
    {
        // Nothing is drawn by it before the first answer.
        Shown::quiet(&mut s.data.permission_setup).macos = macos;
    }
    follow_connection(s);
    follow_watch(s);
    let returned = follow_windows(s, tx);
    take_answers(s, tx);
    show_check_feedback(s, tx);
    request::poll(s, &returned, false, tx);
    crate::shown::write_stamp() != before
}

fn change(s: &mut App, change: impl FnOnce(&mut Held) -> bool) {
    Shown::apply(&mut s.data.permission_setup, change);
}

/// Everything read or asked over one connection ends with it.
fn follow_connection(s: &mut App) {
    let epoch = connection(s);
    let connecting = matches!(Shown::peek(&s.data.link), Link::Connecting);
    let reads = &mut s.data.permission_setup_reads;
    let was = std::mem::replace(&mut reads.epoch, epoch);
    if was != epoch {
        reads.reading = None;
        reads.again = false;
        reads.retry.0.clear();
        reads.press = None;
        reads.followup = None;
        reads.inbox.clear();
        // What the windows show counts as new on the new connection.
        reads.seen.clear();
        change(s, |held| {
            let had = held.found.is_some()
                || held.checking
                || held.check_feedback.busy()
                || held.waiting
                || held.request_epoch != epoch;
            held.found = None;
            held.checking = false;
            held.check_feedback = Default::default();
            held.waiting = false;
            held.request_epoch = epoch;
            held.presses = Presses {
                may_request: epoch.is_some(),
                ..Presses::default()
            };
            had
        });
    }
    if epoch.is_none() && (was.is_some() || !connecting) {
        change(s, |held| {
            let new = held.found != Some(Err(Gone::NoLink));
            held.found = Some(Err(Gone::NoLink));
            new
        });
    }
}

/// Opens, keeps or drops the watch, and takes what it said.
fn follow_watch(s: &mut App) {
    let wanted = s
        .data
        .permission_setup_reads
        .epoch
        .filter(|_| may_watch(s.run()) && !s.windows.ids().is_empty());
    let held = s.data.permission_setup_reads.watch.as_ref();
    if held.map(|watch| watch.epoch) != wanted {
        // The requests an old connection told of say nothing about now.
        s.data.permission_setup_reads.watch = None;
        change(s, |held| held.hints.take(None));
        if let Some(epoch) = wanted {
            open_watch(s, epoch);
        }
    }
    let said = s
        .data
        .permission_setup_reads
        .watch
        .as_mut()
        .and_then(|watch| watch.feed.as_mut()?.take());
    if let Some(listed) = said {
        change(s, |held| held.hints.take(listed.as_deref()));
    }
}

fn open_watch(s: &mut App, epoch: u64) {
    let watch = |feed| Some(Watch { epoch, feed });
    #[cfg(any(test, feature = "test-support"))]
    if let Some(calls) = &mut s.data.permission_setup_reads.calls {
        calls.push(Call::Watch(epoch));
        s.data.permission_setup_reads.watch = watch(None);
        return;
    }
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let wake = live.out.waker.clone();
    let feed = Feed::start(live.runtime.handle(), consumer, epoch, move || wake());
    s.data.permission_setup_reads.watch = watch(Some(feed));
}

/// Reads for what the windows show now that they didn't before.
fn follow_windows(s: &mut App, tx: &mut Tx) -> Vec<WindowId> {
    let now: Vec<(WindowId, Sight)> = s
        .windows
        .ids()
        .into_iter()
        .map(|window| {
            let sight = Sight {
                settings: page::settings_in_sight(s, window),
                commands: crate::panes::commands::is_open(s, window),
                page: page::in_sight(s, window),
                mail: mail_access::visible(s, window),
                active: *Shown::peek(&s.windows.get(window).window_active),
            };
            (window, sight)
        })
        .collect();
    let hinted = !Shown::peek(&s.data.permission_setup)
        .hints
        .shown()
        .is_empty();
    // The guide belongs to the page that opened it. A switch to System
    // Settings leaves that page in place; navigating away from it does not.
    if let Some(owner) = crate::permission_card::owner(s) {
        let shows =
            |(window, sight): &(WindowId, Sight)| *window == owner && (sight.page || sight.mail);
        if s.data.permission_setup_reads.seen.iter().any(shows) && !now.iter().any(shows) {
            crate::permission_card::close(s);
        }
        // macOS doesn't say whether a folder is allowed; only the reader
        // finds out. Once it no longer asks for System Settings, the card is
        // done, and would only stand in front of the page.
        let guided = s.data.permission_setup_reads.guided.as_ref();
        if guided.is_some_and(|reader| !reader.needs_settings(s, owner)) {
            crate::permission_card::close(s);
            s.data.permission_setup_reads.guided = None;
        }
    }
    let reads = &mut s.data.permission_setup_reads;
    let was = std::mem::replace(&mut reads.seen, now);
    let hint_came = !std::mem::replace(&mut reads.hinted, hinted) && hinted;
    let before = |window: WindowId| {
        was.iter()
            .find(|(held, _)| *held == window)
            .map(|(_, sight)| *sight)
            .unwrap_or_default()
    };
    let came = |test: fn(Sight, Sight) -> bool| {
        reads
            .seen
            .iter()
            .any(|(window, now)| test(before(*window), *now))
    };
    let to_page = came(|was, now| {
        (now.page && (!was.page || now.active && !was.active)) || now.mail && !was.mail
    });
    let to_settings = came(|was, now| now.settings && !was.settings);
    let to_commands = came(|was, now| now.commands && !was.commands);
    let page = reads.seen.iter().any(|(_, now)| now.page || now.mail);
    let left = !page && was.iter().any(|(_, was)| was.page || was.mail);
    // Both Full Disk Access rows say unknown even when access works. Read
    // each ticked ability once on return, not on every permission check.
    let returned: Vec<_> = reads
        .seen
        .iter()
        .filter_map(|(id, now)| {
            let previous = before(*id);
            (now.mail && previous.mail && now.active && !previous.active).then_some(*id)
        })
        .collect();
    let permission_returns = reads
        .seen
        .iter()
        .filter_map(|(id, now)| {
            let previous = before(*id);
            (now.page && previous.page && now.active && !previous.active).then_some(*id)
        })
        .collect();
    for window in returned {
        mail_access::returned(s, window);
    }
    if left {
        leave(s);
    }
    if to_page {
        check(s);
    } else if !page && to_settings {
        start(s, true);
    } else if !page && (to_commands || hint_came) {
        start(s, false);
    } else if page {
        check_later(s, tx);
    }
    permission_returns
}

/// Checks once more after a pause while the page has nothing to list. The
/// page keeps its line meanwhile: nobody pressed anything.
fn check_later(s: &mut App, tx: &mut Tx) {
    let now = Instant::now();
    let retry = &s.data.permission_setup_reads.retry.0;
    if retry.is_due(&(), now) {
        start(s, true);
    } else if let Some(at) = retry.pause_ends(&()) {
        tx.wake_after(at.saturating_duration_since(now));
    }
}

/// The last window left the page. Its states stay, so the next visit starts
/// with them and moves only where something changed; that visit reads them
/// afresh. Nothing that a press left on the page stays.
fn leave(s: &mut App) {
    request::cancel(s);
    let reads = &mut s.data.permission_setup_reads;
    reads.again = false;
    reads.retry.0.clear();
    reads.press = None;
    change(s, |held| {
        held.checking = false;
        held.check_feedback = Default::default();
        held.waiting = false;
        held.presses.failed = None;
        held.presses.unverified.clear();
        true
    });
}

/// Reads the page's rows and states afresh, or once more after the read on
/// its way.
fn check(s: &mut App) {
    if s.data.permission_setup_reads.reading.is_some() {
        s.data.permission_setup_reads.again = true;
    } else {
        start(s, true);
    }
    if s.data.permission_setup_reads.epoch.is_some() {
        change(s, |held| !std::mem::replace(&mut held.checking, true));
    }
}

/// The person pressed Check again in a window that shows the page.
pub(crate) fn check_again(s: &mut App, tx: &mut Tx) {
    if asks(s)
        && page::in_sight(s, s.windows.id_of(tx.window_key()))
        && Shown::peek(&s.data.permission_setup).can_check()
    {
        check(s);
        request::poll(s, &[], true, tx);
        let now = crate::gate::now(s);
        change(s, |held| {
            if held.checking {
                held.check_feedback = crate::ui::action::Waiting::start(now);
            }
            held.checking
        });
        s.wake_for_poll();
    }
}

fn show_check_feedback(s: &mut App, tx: &mut Tx) {
    const WAKE: rune::WakeKey = rune::WakeKey::new(0x4d41_4350_4552_4d43);
    let now = crate::gate::now(s);
    let previous = Shown::peek(&s.data.permission_setup).check_feedback;
    let next = previous.advance(now);
    if next != previous {
        change(s, |held| {
            held.check_feedback = next;
            true
        });
    }
    next.wake(now, WAKE, tx);
}

fn start(s: &mut App, whole: bool) {
    let reads = &mut s.data.permission_setup_reads;
    if reads.epoch.is_none() || reads.reading.is_some() {
        return;
    }
    let serial = reads.next();
    reads.reading = Some((serial, whole));
    reads.retry.0.begin(&());
    let names = reads.names.clone();
    send(
        s,
        if whole {
            Call::Check(serial)
        } else {
            Call::List(serial)
        },
        move |consumer| async move {
            let found = if whole {
                wire::check(&*consumer, &names).await
            } else {
                wire::list(&*consumer).await.map(Reading::listed)
            };
            Answer::Read(serial, found)
        },
    );
}

/// Sends `call` as `run` over the connection, and queues its answer for the
/// poll. A test keeps the call instead.
fn send<F: Future<Output = Answer> + Send + 'static>(
    s: &mut App,
    call: Call,
    run: impl FnOnce(Arc<SubcConsumer>) -> F + Send + 'static,
) {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(calls) = &mut s.data.permission_setup_reads.calls {
        calls.push(call);
        return;
    }
    let _ = call;
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let answer = run(consumer).await;
        out.change(move |data| data.permission_setup_answered(answer));
    });
}

impl Data {
    pub(crate) fn permission_setup_answered(&mut self, answer: Answer) {
        self.permission_setup_reads.inbox.push(answer);
    }
}

fn take_answers(s: &mut App, tx: &mut Tx) {
    drop_left_press(s);
    let here = s.windows.id_of(tx.window_key());
    for answer in std::mem::take(&mut s.data.permission_setup_reads.inbox) {
        let serial = answer.serial();
        if let Answer::Read(_, found) = answer {
            take_read(s, serial, found);
            continue;
        }
        let answer = match answer {
            Answer::Requested(_, reply) if request::is_followup(s, serial) => {
                request::take_followup(s, reply);
                continue;
            }
            answer => answer,
        };
        let press = s.data.permission_setup_reads.press.as_ref();
        let Some(window) = press
            .filter(|press| press.serial == serial)
            .map(|press| press.window)
        else {
            continue;
        };
        if window == here {
            take_press(s, answer, tx);
        } else {
            // The card opens from the window the press was made in, so the
            // answer waits for that window's own poll.
            s.data.permission_setup_reads.inbox.push(answer);
        }
    }
}

fn take_read(s: &mut App, serial: u64, found: Result<Reading, Gone>) {
    let was_empty = Shown::peek(&s.data.permission_setup).found == Some(Err(Gone::Empty));
    let reads = &mut s.data.permission_setup_reads;
    let Some((_, whole)) = reads.reading.filter(|(held, _)| *held == serial) else {
        return;
    };
    reads.reading = None;
    if matches!(found, Err(Gone::Empty)) && !was_empty {
        // Once, not for each check that finds nothing again.
        alfonso_core::log_line!("computer permissions: CortexKit listed nothing that needs one");
    }
    let still_empty = if matches!(found, Err(Gone::Empty)) {
        let since = *reads.empty_since.get_or_insert_with(Instant::now);
        since.elapsed() >= rules::EMPTY_FOR_LONG
    } else {
        reads.empty_since = None;
        false
    };
    if whole && matches!(found, Err(Gone::Empty | Gone::Unreadable)) {
        reads.retry.0.failed((), Instant::now());
    } else {
        reads.retry.0.answered(&());
    }
    let again = std::mem::take(&mut reads.again);
    if let Ok(reading) = &found {
        close_card_once_allowed(s, reading);
        request::checked(s, serial, reading);
    }
    let now = crate::gate::now(s);
    change(s, |held| {
        let checking_changed = std::mem::replace(&mut held.checking, again) != again;
        let mut new = held.presses.failed.take().is_some() || !held.presses.unverified.is_empty();
        held.presses.unverified.clear();
        if let Ok(reading) = &found {
            let before = held.presses.requested.len();
            held.presses.take_read(serial, reading);
            new |= before != held.presses.requested.len();
        } else if found == Err(Gone::Empty) {
            new |= !held.presses.requested.is_empty();
            held.presses.requested.clear();
        }
        new |= held.remember_listing(&found);
        new |= std::mem::replace(&mut held.still_empty, still_empty) != still_empty;
        let found = Some(match (&held.found, found) {
            (Some(Ok(before)), Ok(reading)) => Ok(reading.or_checked(before)),
            (_, found) => found,
        });
        new |= held.found != found;
        held.found = found;
        if whole && !again && held.check_feedback.busy() {
            let next = held.check_feedback.answered(now, !new, !held.has_no_link());
            new |= next != held.check_feedback;
            held.check_feedback = next;
        }
        new || checking_changed
    });
    if again {
        start(s, true);
    }
}

/// The card beside System Settings has done its work once a fresh answer
/// says that the permission it is for is allowed. A drop alone says nothing.
pub(crate) fn close_card_once_allowed(s: &mut App, reading: &Reading) {
    if crate::permission_card::open_for(s).is_some_and(|permission| reading.allows(permission)) {
        crate::permission_card::close(s);
    }
}

/// A press whose window closed or left the page does nothing more.
fn drop_left_press(s: &mut App) {
    let left = s
        .data
        .permission_setup_reads
        .press
        .as_ref()
        .is_some_and(|press| {
            !s.windows.has(press.window)
                || !match &press.ability {
                    None => {
                        page::in_sight(s, press.window)
                            && (press.began.is_none()
                                || Shown::peek(&s.data.permission_setup).contains(&press.row))
                    }
                    Some(target) => {
                        target.shown(s, press.window)
                            && Shown::peek(&s.data.permission_setup).offers(&press.row, press.to)
                    }
                }
        });
    if left {
        s.data.permission_setup_reads.press = None;
        change(s, |held| std::mem::take(&mut held.waiting));
    }
}

/// The person pressed Open System Settings or Show in Finder on `row`.
/// Subconscious is asked for exactly that row's file, for this press alone.
/// A window that a script drives, or that is drawn for a picture, opens
/// nothing on the computer.
pub(crate) fn press(s: &mut App, row: VerifiedRow, to: To, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if page::in_sight(s, window)
        && (to != To::Settings || !Shown::peek(&s.data.permission_setup).offers_request(&row))
    {
        resolve_press(s, row, to, window, None);
    }
}

pub(crate) fn for_ability(s: &mut App, row: VerifiedRow, target: mail_access::Target, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if target.shown(s, window) {
        resolve_press(s, row, To::Settings, window, Some(target));
    }
}

fn resolve_press(
    s: &mut App,
    row: VerifiedRow,
    to: To,
    window: WindowId,
    ability: Option<mail_access::Target>,
) {
    if s.windows.get(window).gate.looks_only() || !asks(s) {
        return;
    }
    let held = Shown::peek(&s.data.permission_setup);
    // An ability's row leads to the list as long as its reader refuses, also
    // when the permission itself was last seen as allowed.
    let offered = match &ability {
        Some(_) => held.contains(&row),
        None => held.offers(&row, to),
    };
    if held.waiting || !offered {
        return;
    }
    if s.data.permission_setup_reads.epoch.is_none() {
        return;
    }
    request::cancel(s);
    let reads = &mut s.data.permission_setup_reads;
    let serial = reads.next();
    reads.press = Some(Press {
        serial,
        window,
        row: row.clone(),
        to,
        ability,
        listed: false,
        began: None,
    });
    change(s, |held| {
        held.waiting = true;
        held.presses.failed = None;
        true
    });
    resolve(s, serial, row);
}

fn resolve(s: &mut App, serial: u64, row: VerifiedRow) {
    send(
        s,
        Call::Resolve(serial, row.clone()),
        move |consumer| async move {
            Answer::File(serial, wire::resolve_pressed(&*consumer, &row).await)
        },
    );
}

/// Carries out a press once its answer came, in the window it was made in.
fn take_press(s: &mut App, answer: Answer, tx: &mut Tx) {
    let Some(press) = s.data.permission_setup_reads.press.take() else {
        return;
    };
    let why = match answer {
        Answer::Read(..) => return,
        Answer::Requested(_, reply) => {
            request::take_first(s, press, reply);
            return;
        }
        Answer::Revealed(_, shown) => (!shown).then_some(NoFile::Failed),
        Answer::File(_, Err(why)) => Some(why),
        Answer::File(serial, Ok(file)) => match press.to {
            To::Settings => {
                if press.began.is_some() && request::was_granted(s, &press.row) {
                    // The person came back with a grant while the program's
                    // file was being checked. There is nothing to open.
                    change(s, |held| std::mem::take(&mut held.waiting));
                    return;
                }
                s.data.permission_setup_reads.guided = press.ability.clone();
                let handoff = press.row.handoff(file);
                if press.listed {
                    crate::permission_card::open_listed(handoff, true, s, tx);
                } else {
                    crate::permission_card::open(handoff, s, tx);
                }
                None
            }
            To::Finder => {
                // The file is looked at again right before it is shown.
                match file.path_now().map(Path::to_owned) {
                    Some(path) => {
                        s.data.permission_setup_reads.press = Some(press);
                        let call = Call::Reveal(serial, path.clone());
                        send(s, call, move |_| async move {
                            let shown = alfonso_open_with::reveal(&path);
                            if let Err(error) = &shown {
                                alfonso_core::log_line!(
                                    "computer permissions: showing a program in its folder failed: {error}"
                                );
                            }
                            Answer::Revealed(serial, shown.is_ok())
                        });
                        return;
                    }
                    None => Some(NoFile::Failed),
                }
            }
        },
    };
    // The list opens without the card, too, so that a press is never without
    // an answer. The row says that the app couldn't be offered.
    if why.is_some() && press.ability.is_some() {
        let guide =
            Shown::peek(&s.data.permission_setup).guide(press.row.feature, press.row.permission);
        crate::permission_card::open_without_card(guide.address(press.row.permission), s);
    }
    change(s, |held| {
        held.waiting = false;
        match why {
            None => {}
            Some(NoFile::Unverified) => held.presses.unverified.push(press.row),
            Some(NoFile::Failed) => held.presses.failed = Some(press.row),
        }
        true
    });
}

/// The person closed the hint for `feature`.
pub(crate) fn close_hint(s: &mut App, feature: rules::Feature) {
    change(s, |held| held.hints.close(feature));
}

/// The major and minor versions of macOS decide what System
/// Settings calls each permission.
#[cfg(all(target_os = "macos", not(any(test, feature = "test-support"))))]
fn macos_version() -> Option<(i64, i64)> {
    let version = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    Some((
        i64::try_from(version.majorVersion).ok()?,
        i64::try_from(version.minorVersion).ok()?,
    ))
}

/// A test names the version itself, so it draws the same on every system.
#[cfg(any(not(target_os = "macos"), test, feature = "test-support"))]
fn macos_version() -> Option<(i64, i64)> {
    None
}

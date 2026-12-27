//! Settings' Computer permissions page: when it reads, the watch for the
//! programs that wait for a permission, and the press on one permission.
//!
//! The page reads when a window comes to it, when the person comes back to
//! a window that shows it, and on Check again; never on a timer and never
//! while no window shows it. Only the list of what needs a permission is
//! also read when Settings or the command list comes into sight, and when a
//! hint appears, since the page is listed only while there is one.
//!
//! Only macOS keeps such permissions, so on any other system the app asks
//! nothing here. None of these calls changes a permission: a press asks only
//! which file is the program's, and the person gives the permission in
//! System Settings.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use alfonso_core::panes::settings::computer_permissions::{self as rules, Hints, Presses};
use alfonso_core::wire::Link;
use alfonso_core::wire::permission_setup::{
    self as wire, Feed, Gone, NoFile, Reading, VerifiedFile, VerifiedRow,
};
use rune::Tx;
use subc_client_rs::SubcConsumer;

use super::Data;
use crate::instance::Run;
use crate::panes::settings::computer_permissions as page;
use crate::shown::Shown;
use crate::state::{App, WindowId};

#[cfg(test)]
pub(crate) mod tests;

/// What the page and the hint are drawn from.
#[derive(Default)]
pub(crate) struct Held {
    /// What was last read, or why there is nothing. None before the first
    /// answer.
    found: Option<Result<Reading, Gone>>,
    /// Whether a check is on its way. The last states stay meanwhile.
    pub(crate) checking: bool,
    presses: Presses,
    /// Whether a press waits for its answer.
    waiting: bool,
    pub(crate) hints: Hints,
    /// This Mac's macOS, by whose names the page calls the permissions.
    macos: (i64, i64),
}

impl Held {
    pub(crate) fn guide(
        &self,
        permission: subc_client_rs::PermissionSetupPermission,
    ) -> alfonso_core::permission_card::Guide {
        alfonso_core::permission_card::Guide::for_mac(permission, self.macos)
    }

    #[cfg(all(test, unix))]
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
        matches!(self.found, Some(Ok(_)))
    }

    /// Whether a check has said what macOS allows.
    pub(crate) fn was_checked(&self) -> bool {
        matches!(&self.found, Some(Ok(reading)) if reading.was_checked())
    }

    /// Whether Check again can do something now.
    pub(crate) fn can_check(&self) -> bool {
        !self.checking && !self.has_no_link()
    }

    /// Whether the page has no rows because the link is down.
    pub(crate) fn has_no_link(&self) -> bool {
        self.found == Some(Err(Gone::NoLink))
    }

    /// Whether a press waits for its answer. Until it comes, no other goes.
    pub(crate) fn press_waits(&self) -> bool {
        self.waiting
    }

    /// Stands in for a check's answer and this Mac's system in a scene or a
    /// test, which have neither.
    pub(crate) fn hold(&mut self, found: Result<Reading, Gone>, macos: i64) {
        self.found = Some(found);
        self.macos = (macos, 0);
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

    /// Whether the page still offers `to` on `row`: a press can come from a
    /// button drawn before the last check.
    fn offers(&self, row: &VerifiedRow, to: To) -> bool {
        self.rows()
            .and_then(Result::ok)
            .into_iter()
            .flatten()
            .flat_map(|held| held.lines)
            .any(|line| {
                line.press.as_ref() == Some(row) && (to == To::Settings || line.finder.is_some())
            })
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
    page: bool,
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
    /// Shows the file in its folder.
    Reveal(u64, PathBuf),
    /// The watch, on the connection with this number. Only a test keeps it
    /// as a call; the app holds the open watch itself.
    #[cfg(test)]
    Watch(u64),
}

/// What a call came back with, by the call's number.
pub(crate) enum Answer {
    Read(u64, Result<Reading, Gone>),
    File(u64, Result<VerifiedFile, NoFile>),
    /// Whether the file was shown in its folder.
    Revealed(u64, bool),
}

impl Answer {
    fn serial(&self) -> u64 {
        match self {
            Self::Read(serial, _) | Self::File(serial, _) | Self::Revealed(serial, _) => *serial,
        }
    }
}

struct Press {
    serial: u64,
    window: WindowId,
    row: VerifiedRow,
    to: To,
}

/// The open watch. A test's has no feed; it only stands for one.
struct Watch {
    epoch: u64,
    feed: Option<Feed>,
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
    seen: Vec<(WindowId, Sight)>,
    hinted: bool,
    press: Option<Press>,
    watch: Option<Watch>,
    inbox: Vec<Answer>,
    /// Stands in for the connection in a test: each call is kept here
    /// instead of sent.
    #[cfg(test)]
    pub(crate) calls: Option<Vec<Call>>,
    /// The system a test stands in for: macOS or another.
    #[cfg(test)]
    pub(crate) test_macos: Option<bool>,
    /// The number of the test's connection, while it has one.
    #[cfg(test)]
    pub(crate) test_epoch: Option<u64>,
}

impl Reads {
    /// Whether this system keeps such permissions at all.
    fn on_macos(&self) -> bool {
        #[cfg(test)]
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
    #[cfg(test)]
    if reads.calls.is_some() {
        return reads.on_macos();
    }
    reads.on_macos() && Shown::peek(&s.live).is_some()
}

/// The number of the connection the calls go out on, while there is one.
fn connection(s: &App) -> Option<u64> {
    #[cfg(test)]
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
    follow_windows(s);
    take_answers(s, tx);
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
        reads.press = None;
        reads.inbox.clear();
        // What the windows show counts as new on the new connection.
        reads.seen.clear();
        change(s, |held| {
            let had = held.found.is_some() || held.checking || held.waiting;
            held.found = None;
            held.checking = false;
            held.waiting = false;
            held.presses = Presses::default();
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
    #[cfg(test)]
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
fn follow_windows(s: &mut App) {
    let now: Vec<(WindowId, Sight)> = s
        .windows
        .ids()
        .into_iter()
        .map(|window| {
            let sight = Sight {
                // The command list has a row for the page, too.
                settings: page::settings_in_sight(s, window)
                    || crate::panes::commands::is_open(s, window),
                page: page::in_sight(s, window),
                active: *Shown::peek(&s.windows.get(window).window_active),
            };
            (window, sight)
        })
        .collect();
    let hinted = !Shown::peek(&s.data.permission_setup)
        .hints
        .shown()
        .is_empty();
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
    let to_page = came(|was, now| now.page && (!was.page || now.active && !was.active));
    let to_settings = came(|was, now| now.settings && !was.settings);
    let page = reads.seen.iter().any(|(_, now)| now.page);
    let left = !page && was.iter().any(|(_, was)| was.page);
    if left {
        leave(s);
    }
    if to_page {
        check(s);
    } else if !page && (to_settings || hint_came) {
        start(s, false);
    }
}

/// The last window left the page. A state is only as good as the moment it
/// was read, so none waits there for the next visit; an answer still on its
/// way does nothing.
fn leave(s: &mut App) {
    let reads = &mut s.data.permission_setup_reads;
    if matches!(reads.reading, Some((_, true))) {
        reads.reading = None;
    }
    reads.again = false;
    reads.press = None;
    change(s, |held| {
        if let Some(Ok(reading)) = &mut held.found {
            *reading = reading.without_states();
        }
        held.checking = false;
        held.waiting = false;
        held.presses = Presses::default();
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
        s.wake_for_poll();
    }
}

fn start(s: &mut App, whole: bool) {
    let reads = &mut s.data.permission_setup_reads;
    if reads.epoch.is_none() || reads.reading.is_some() {
        return;
    }
    let serial = reads.next();
    reads.reading = Some((serial, whole));
    send(
        s,
        if whole {
            Call::Check(serial)
        } else {
            Call::List(serial)
        },
        move |consumer| async move {
            let found = if whole {
                wire::check(&*consumer).await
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
    #[cfg(test)]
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
    let reads = &mut s.data.permission_setup_reads;
    if reads.reading.is_none_or(|(held, _)| held != serial) {
        return;
    }
    reads.reading = None;
    let again = std::mem::take(&mut reads.again);
    if let Ok(reading) = &found {
        close_card_once_allowed(s, reading);
    }
    change(s, |held| {
        let mut new = std::mem::replace(&mut held.checking, again) != again;
        let presses = std::mem::take(&mut held.presses);
        new |= presses != Presses::default();
        let found = Some(found);
        new |= held.found != found;
        held.found = found;
        new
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
        .is_some_and(|press| !s.windows.has(press.window) || !page::in_sight(s, press.window));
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
    if s.windows.get(window).gate.looks_only() || !asks(s) || !page::in_sight(s, window) {
        return;
    }
    let held = Shown::peek(&s.data.permission_setup);
    if held.waiting || !held.offers(&row, to) {
        return;
    }
    let reads = &mut s.data.permission_setup_reads;
    if reads.epoch.is_none() {
        return;
    }
    let serial = reads.next();
    reads.press = Some(Press {
        serial,
        window,
        row: row.clone(),
        to,
    });
    change(s, |held| {
        held.waiting = true;
        held.presses.failed = None;
        true
    });
    send(
        s,
        Call::Resolve(serial, row.clone()),
        move |consumer| async move { Answer::File(serial, wire::resolve(&*consumer, &row).await) },
    );
}

/// Carries out a press once its answer came, in the window it was made in.
fn take_press(s: &mut App, answer: Answer, tx: &mut Tx) {
    let Some(press) = s.data.permission_setup_reads.press.take() else {
        return;
    };
    let why = match answer {
        Answer::Read(..) => return,
        Answer::Revealed(_, shown) => (!shown).then_some(NoFile::Failed),
        Answer::File(_, Err(why)) => Some(why),
        Answer::File(serial, Ok(file)) => match press.to {
            To::Settings => {
                crate::permission_card::open(press.row.handoff(file), s, tx);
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
#[cfg(all(target_os = "macos", not(test)))]
fn macos_version() -> Option<(i64, i64)> {
    let version = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    Some((
        i64::try_from(version.majorVersion).ok()?,
        i64::try_from(version.minorVersion).ok()?,
    ))
}

/// A test names the version itself, so it draws the same on every system.
#[cfg(any(not(target_os = "macos"), test))]
fn macos_version() -> Option<(i64, i64)> {
    None
}

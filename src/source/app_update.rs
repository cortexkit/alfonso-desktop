//! Restarts Alfonso into a version of it that waits. The installed `ck`
//! starts a helper that puts the version in place once this app has closed
//! and, for a restart, opens it again (`alfonso_core::app_update`).
//!
//! A press of Restart runs the command and the app quits only on its
//! answer `started`, only for that very press, and only while the dialog
//! it was pressed in still stands and the report still says that this
//! version waits. Quitting while a version waits runs the command without
//! the reopening and waits for nothing.
//!
//! This also keeps what the status bar says after an update.

use std::rc::Rc;
use std::sync::{Arc, Mutex};

use alfonso_core::app_update::{self as rules, After};
use alfonso_core::panes::settings::updates::{ALFONSO, Notes};
use alfonso_core::saved_copies::News;
use alfonso_core::wire::updates::{Reading, Report};
use rune::{Tx, Waker};

use crate::instance::Run;
use crate::shown::{Shown, ShownBy};
use crate::state::saved_files::{self, Kept};
use crate::state::{App, WindowId};

#[cfg(test)]
tests_in! { source:
    #[path = "app_update_tests.rs"]
    mod tests;
}

/// What starts the command. The app's own runs `ck`; a test gives one that
/// only writes down what it was asked for, so none starts a program.
pub(crate) trait Runner {
    /// Starts the restart. Its one line goes to `answer`.
    fn restart(&self, answer: Answer);
    /// The app is closing: starts putting the version in place, and waits
    /// for nothing.
    fn at_quit(&self);
}

/// The answers that came since the last poll: each press's number, and the
/// command's one line, or none.
type Inbox = Arc<Mutex<Vec<(u64, Option<Vec<u8>>)>>>;

/// Where the answer to one press goes.
#[derive(Clone)]
pub(crate) struct Answer {
    press: u64,
    inbox: Inbox,
    waker: Option<Waker>,
}

impl Answer {
    pub(crate) fn give(&self, line: Option<Vec<u8>>) {
        self.inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((self.press, line));
        if let Some(wake) = &self.waker {
            wake();
        }
    }
}

/// The press whose answer the app waits for: no other answer counts.
#[derive(Debug, PartialEq, Eq)]
struct Pending {
    press: u64,
    window: WindowId,
    /// The opening of the dialog it was pressed in.
    opening: u64,
    version: String,
}

#[derive(Default)]
pub(crate) struct State {
    /// None in a run that may start nothing.
    runner: Option<Rc<dyn Runner>>,
    pending: Option<Pending>,
    inbox: Inbox,
    presses: u64,
    openings: u64,
    /// The version the last report that spoke of Alfonso said is put in
    /// place once it closes.
    waiting: Option<String>,
    /// The failed installation last written to the log, so each is written
    /// once.
    logged: Option<rules::Placement>,
    /// The report last looked at, so an unchanged one costs a poll nothing.
    report: Option<u64>,
    /// The app is closing on `started`: the helper is at work already.
    leaving: bool,
    /// The number the app last asked under with no question open, once
    /// CortexKit's service had restarted.
    by_itself: Option<u64>,
    /// The answer to that is still to come.
    itself_out: bool,
    /// The record of which version ran last, in the person's own window.
    kept: Option<Kept>,
    /// What the status bar says, and the one window that says it.
    news: Option<(News, WindowId)>,
}

/// Whether `run` may start the command: only the person's own window in
/// the regular app, never one that only looks or draws pictures.
fn may_start(run: Run) -> bool {
    !run.draws_pictures() && run.desktop(|| ()).is_some()
}

impl State {
    /// The state a start opens with. `kept` came from the saved files before
    /// anything read them.
    pub(crate) fn opened(run: Run) -> Self {
        Self {
            kept: may_start(run).then(saved_files::kept).flatten(),
            ..Self::default()
        }
    }

    /// A number for one opening of the dialog.
    pub(crate) fn next_opening(&mut self) -> u64 {
        self.openings += 1;
        self.openings
    }

    /// What the status bar of `window` says about the update.
    pub(crate) fn news(&self, window: WindowId) -> Option<&News> {
        self.news
            .as_ref()
            .and_then(|(news, shown)| (*shown == window).then_some(news))
    }

    /// Has `runner` stand in for `ck`, for a test.
    #[cfg(test)]
    pub(crate) fn stand_in(&mut self, runner: Rc<dyn Runner>) {
        self.runner = Some(runner);
    }

    /// Gives this copy the record in `folder`, as its own start does.
    #[cfg(test)]
    pub(crate) fn keep_record(&mut self, folder: &std::path::Path, now: i64) {
        self.kept = Some(Kept::start(folder, "0.1.0", now));
    }

    /// Shows `news` in `window` for a picture.
    pub(crate) fn show_news(&mut self, news: News, window: WindowId) {
        self.news = Some((news, window));
    }
}

/// Gives the app what starts the command, once it has a link.
pub(crate) fn connect(s: &mut App) {
    #[cfg(not(test))]
    if may_start(s.run())
        && !s.windows.iter().any(|window| window.gate.looks_only())
        && let Some(live) = Shown::peek(&s.live).as_ref()
    {
        let runner = Rc::new(live::Ck(live.runtime.handle().clone()));
        Shown::quiet(&mut s.app_update).runner = Some(runner);
    }
    #[cfg(test)]
    let _ = s;
}

/// Whether the facts still say that `version` waits for Alfonso to restart.
pub(crate) fn waits(s: &App, version: &str) -> bool {
    Shown::peek(&s.data.updates)
        .as_ref()
        .and_then(|source| source.facts.restarts_into())
        == Some(version)
}

/// Runs the restart for the press in `window` on its dialog's `opening`.
/// Only a press the input gate let through calls this. An earlier press's
/// answer counts for nothing from here on.
pub(crate) fn restart(s: &mut App, window: WindowId, opening: u64, version: String) {
    let waker = s.poll_waker();
    let state = Shown::quiet(&mut s.app_update);
    state.presses += 1;
    state.pending = Some(Pending {
        press: state.presses,
        window,
        opening,
        version,
    });
    let answer = Answer {
        press: state.presses,
        inbox: state.inbox.clone(),
        waker,
    };
    match state.runner.clone() {
        Some(runner) => runner.restart(answer),
        None => answer.give(None),
    }
}

/// Whether the answer to a press of Restart is still to come.
pub(crate) fn awaits_answer(s: &App) -> bool {
    let state = Shown::peek(&s.app_update);
    state.pending.is_some() || state.leaving
}

/// Whether the app closes for a press of Restart, and a new version opens.
pub(crate) fn leaving(s: &App) -> bool {
    Shown::peek(&s.app_update).leaving
}

/// Runs the same command to have Alfonso opened again after CortexKit's
/// service restarted: a version can wait then, since an update restarts the
/// service too. The answer goes to
/// [`crate::module_health::recovery::restarted::answered`].
pub(crate) fn open_again(s: &mut App) {
    let waker = s.poll_waker();
    let state = Shown::quiet(&mut s.app_update);
    if state.itself_out {
        return;
    }
    state.presses += 1;
    state.by_itself = Some(state.presses);
    state.itself_out = true;
    let answer = Answer {
        press: state.presses,
        inbox: state.inbox.clone(),
        waker,
    };
    match state.runner.clone() {
        Some(runner) => runner.restart(answer),
        None => answer.give(None),
    }
}

/// Takes the command's answer, what the report says of the versions, and
/// lets the status bar's line go after its day.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    observe(s);
    let news = keep_news(s);
    let answers = {
        let mut inbox = Shown::peek(&s.app_update)
            .inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *inbox)
    };
    let mut changed = false;
    for (press, line) in answers {
        changed |= answered(s, press, line.as_deref(), tx);
    }
    changed || news
}

/// The answer to `press` came. Anything but the answer the app waits for
/// is dropped: one to an earlier press, a second one to the same press, or
/// one whose dialog has closed.
fn answered(s: &mut App, press: u64, line: Option<&[u8]>, tx: &mut Tx) -> bool {
    let state = Shown::quiet(&mut s.app_update);
    if state.by_itself == Some(press) && std::mem::take(&mut state.itself_out) {
        crate::module_health::recovery::restarted::answered(s, line);
        return true;
    }
    let Some(pending) = Shown::quiet(&mut s.app_update)
        .pending
        .take_if(|pending| pending.press == press)
    else {
        alfonso_core::log_line!("restart: an answer nobody waits for was dropped");
        return false;
    };
    if !crate::dialog::restart::awaits(s, pending.window, pending.opening) {
        alfonso_core::log_line!("restart: the answer came after its dialog had closed");
        return false;
    }
    let after = rules::after(line, &pending.version, waits(s, &pending.version));
    alfonso_core::log_line!("restart: {after:?}");
    match after {
        After::Quit => {
            Shown::quiet(&mut s.app_update).leaving = true;
            tx.quit();
        }
        After::Close => {
            crate::dialog::restart::withdraw(s, pending.window, pending.opening);
            super::software_updates::check_again(s);
        }
        After::Say(said) => {
            crate::dialog::restart::say(s, pending.window, pending.opening, said);
        }
    }
    true
}

/// The app is closing, with everything saved. A version that waits is put
/// in place once it has closed. After `started`, and while the answer to a
/// press is still to come, a helper for it is already on its way. Once the app
/// asked for itself, the helper is on its way or `ck` just said why none is.
pub(crate) fn quitting(s: &mut App) {
    observe(s);
    let state = Shown::quiet(&mut s.app_update);
    if state.waiting.is_none()
        || state.leaving
        || state.pending.is_some()
        || state.by_itself.is_some()
    {
        return;
    }
    // Rune asks once as the app closes. A second asking starts nothing.
    if let Some(runner) = state.runner.take() {
        runner.at_quit();
    }
}

/// Takes in what a new report says: which version of Alfonso waits, and
/// the release notes it links to for one it lists, which no report names
/// any more once that version runs.
fn observe(s: &mut App) {
    let version = Shown::version(&s.data.software);
    if Shown::peek(&s.app_update).report == Some(version) {
        return;
    }
    let status = match &Shown::peek(&s.data.software).0 {
        Report::Snapshot(status) => Some(status.clone()),
        Report::Opening | Report::Unavailable => None,
    };
    let state = Shown::quiet(&mut s.app_update);
    state.report = Some(version);
    let Some(status) = status else { return };
    let placement = rules::Placement::of(&status);
    if let rules::Placement::Failed { version, cause, .. } = &placement
        && state.logged.as_ref() != Some(&placement)
    {
        alfonso_core::log_line!("restart: {version} could not be put in place: {cause}");
        state.logged = Some(placement);
    }
    // A report that says nothing about Alfonso leaves what the last one
    // said.
    let Some(waiting) = rules::waiting(&status) else {
        return;
    };
    state.waiting = rules::placed_at_quit(&status).flatten().map(str::to_owned);
    let (Reading::Checked(report), Some(kept)) = (Reading::from(status.as_ref()), &mut state.kept)
    else {
        return;
    };
    let offered = report
        .updates
        .iter()
        .find(|row| row.id == ALFONSO)
        .and_then(|row| {
            let notes = Notes::from_url(row.notes_url.as_deref()?)?;
            Some((row.to.as_str(), notes))
        });
    kept.change(|record| {
        record.keep_notes(
            offered.as_ref().map(|(version, notes)| (*version, notes)),
            waiting,
        )
    });
}

/// Keeps the status bar's line in the first open window, until its day is
/// over. Returns whether that changed.
fn keep_news(s: &mut App) -> bool {
    let now = ShownBy::peek(&s.model).now;
    let state = Shown::peek(&s.app_update);
    let Some(kept) = &state.kept else {
        return false;
    };
    let news = kept
        .record()
        .news(now)
        .map(|news| (news, s.windows.first_id()));
    if news == state.news {
        return false;
    }
    s.app_update.news = news;
    true
}

/// Whether a copy opened itself again only a short time ago, or this one
/// can't tell because it keeps no record.
pub(crate) fn reopened_lately(s: &App) -> bool {
    let kept = Shown::peek(&s.app_update).kept.as_ref();
    kept.is_none_or(|kept| kept.record().reopened_lately(s.app_clock_ms()))
}

/// Writes down that this copy is about to have itself opened again, for the
/// copy that follows. Returns whether that copy will find it.
pub(crate) fn note_reopening(s: &mut App) -> bool {
    let now = s.app_clock_ms();
    let kept = &mut Shown::quiet(&mut s.app_update).kept;
    kept.as_mut().is_some_and(|kept| {
        kept.change(|record| {
            record.reopens(now);
            true
        })
    })
}

/// Writes down how the windows stand as this copy closes by itself, for the
/// copy that follows: whether the person is in one of them, and which are
/// minimized.
pub(crate) fn note_windows(s: &mut App, minimized: Vec<usize>) {
    let now = s.app_clock_ms();
    let active = (s.windows.iter()).any(|window| *Shown::peek(&window.window_active));
    if let Some(kept) = &mut Shown::quiet(&mut s.app_update).kept {
        kept.change(|record| {
            record.leaves(now, active, minimized);
            true
        });
    }
}

/// The person pressed or closed the status bar's line: it doesn't come
/// back.
pub(crate) fn close_news(s: &mut App) {
    let state = &mut *s.app_update;
    state.news = None;
    if let Some(kept) = &mut state.kept {
        kept.change(|record| {
            record.close_news();
            true
        });
    }
}

#[cfg(not(test))]
mod live {
    use std::process::Stdio;

    use alfonso_core::app_update::{ANSWER_LIMIT, ANSWER_WAIT, args};
    use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, BufReader};
    use tokio::process::Child;

    use super::super::ck;
    use super::{Answer, Runner};

    /// Runs the installed `ck`. Its helper takes no part of this app with
    /// it, so nothing here ends the command, and closing the app waits for
    /// nothing.
    pub(super) struct Ck(pub(super) tokio::runtime::Handle);

    impl Runner for Ck {
        fn restart(&self, answer: Answer) {
            self.0.spawn(async move {
                let mut child = None;
                let line = tokio::time::timeout(ANSWER_WAIT, first_line(&mut child))
                    .await
                    .unwrap_or_else(|_| {
                        alfonso_core::log_line!("restart: ck gave no answer in time");
                        None
                    });
                answer.give(line);
                // Collects the ended command while the app stays open.
                if let Some(mut child) = child {
                    let _ = child.wait().await;
                }
            });
        }

        fn at_quit(&self) {
            let Ok(path) = ck::find() else {
                alfonso_core::log_line!("restart: ck not found; the version keeps waiting");
                return;
            };
            // Tokio's command only holds what the system's own one starts.
            let mut command = ck::command(&path, args(false));
            command.stdin(Stdio::null()).stdout(Stdio::null());
            match ck::detach(&mut command) {
                Ok(()) => alfonso_core::log_line!("restart: the waiting version is put in place"),
                Err(error) => alfonso_core::log_line!("restart: ck could not start: {error}"),
            }
        }
    }

    /// Starts the command into `started` and reads its first line. The
    /// child stays with the caller, so running out of time ends only the
    /// wait.
    async fn first_line(started: &mut Option<Child>) -> Option<Vec<u8>> {
        let Ok(path) = ck::find() else {
            alfonso_core::log_line!("restart: ck not found");
            return None;
        };
        let mut command = ck::command(&path, args(true));
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .kill_on_drop(false);
        let child = started.insert(
            ck::spawn(&mut command)
                .inspect_err(|error| {
                    alfonso_core::log_line!("restart: ck could not start: {error}");
                })
                .ok()?,
        );
        let mut line = Vec::new();
        BufReader::new(child.stdout.take()?.take(ANSWER_LIMIT))
            .read_until(b'\n', &mut line)
            .await
            .ok()?;
        Some(line)
    }
}

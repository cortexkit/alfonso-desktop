//! Connects GitHub to the person's CortexKit account by one run of the
//! installed `ck account relay connect github --json`, asks the same program
//! how the connection stands, and ends the connection. What it prints is
//! read in `alfonso_core::github_relay`; what each line and press means is
//! decided in `alfonso_core::sign_ins::connect_github::run`.
//!
//! One run at a time goes on in the whole app, and Sign-ins & keys, a new
//! project's form and a project's page all show it. Only a press the input
//! gate let through starts, or ends, a connection; the poll here starts
//! nothing but the status read. GitHub's page goes to the browser and
//! nowhere else: whoever has its address can finish the connection.
//!
//! Which repositories somebody hears about ([`Held::coverage`]) comes from
//! Service Connections, which [`coverage`] asks. One that doesn't know the
//! question yet leaves a project's page as it was.

use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use alfonso_core::account_login::{Secret, name_for_log};
use alfonso_core::gate::Operation;
use alfonso_core::github_relay::{self as said, Answer, Event, Line};
use alfonso_core::setup::inputs::Ck;
use alfonso_core::sign_ins::connect_github::run::{Again, Connection, Next};
use alfonso_core::sign_ins::connect_github::{Action, INSTALLATIONS, State};
use alfonso_core::wire::connections::coverage::Known;
use rune::{Tx, Waker};

use super::ck;
use crate::shared_clock;
use crate::shown::Shown;
use crate::state::{App, WindowId};
use crate::views::Component;

mod coverage;
mod program;
#[cfg(test)]
mod script;
#[cfg(test)]
tests_in! { source: mod tests; }

use program::Child;

/// How long the app waits for the status, which asks the account service.
const STATUS_WAIT: Duration = Duration::from_secs(30);
/// How long the app waits for a disconnect. The program goes on to its own
/// end even when nobody waits for it any more.
const DISCONNECT_WAIT: Duration = Duration::from_secs(120);

/// What the programs said, on its way to the window. The number names the
/// run or the read, so a late answer of an earlier one changes nothing.
enum Arrived {
    Line(u64, Line),
    /// The run's program ended, or never started.
    Ended {
        number: u64,
        started: bool,
    },
    /// The status, or none when it took too long.
    Status(u64, Option<Answer>),
    Disconnected(u64, Option<Answer>),
    /// What Service Connections said of each repository asked about, or none
    /// when it said nothing this app can read.
    Coverage(u64, Option<Vec<(String, Known)>>),
}

#[derive(Clone)]
struct Out(Sender<Arrived>, Waker);

impl Out {
    fn send(&self, arrived: Arrived) {
        if self.0.send(arrived).is_ok() {
            (self.1)();
        }
    }
}

/// A place that shows the connection, by its window's number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    SignIns(u64),
    NewProject(u64),
    Project(u64),
}

#[derive(Default)]
pub(crate) struct Held {
    pub(crate) state: State,
    /// What is known of each GitHub repository (`owner/name`), separately
    /// from how many repositories the connection watches in all.
    pub(crate) coverage: HashMap<String, Known>,
    driver: Driver,
}

/// What no page draws. Changes to it are borrowed quietly, and what they
/// come to is written to [`Held::state`].
struct Driver {
    send: Sender<Arrived>,
    arrived: Receiver<Arrived>,
    numbers: u64,
    connection: Connection,
    /// The run or the disconnect under way.
    run: Option<u64>,
    child: Option<Child>,
    /// The window of the press, for which GitHub's page opens.
    window: Option<WindowId>,
    /// The window from which GitHub's page of repositories was opened, and
    /// whether the person has gone there since. What they chose shows once
    /// they come back.
    choosing: Option<(WindowId, bool)>,
    /// The status read under way.
    reading: Option<u64>,
    /// The status is to be read once a place shows it.
    due: bool,
    seen: BTreeSet<Place>,
    asking: coverage::Asking,
    #[cfg(test)]
    script: Option<script::Script>,
}

impl Default for Driver {
    fn default() -> Self {
        let (send, arrived) = channel();
        Self {
            send,
            arrived,
            numbers: 0,
            connection: Connection::default(),
            run: None,
            child: None,
            window: None,
            choosing: None,
            reading: None,
            due: false,
            seen: BTreeSet::new(),
            asking: coverage::Asking::default(),
            #[cfg(test)]
            script: None,
        }
    }
}

impl Driver {
    fn next_number(&mut self) -> u64 {
        self.numbers += 1;
        self.numbers
    }

    /// Ends the run's program, which dropping it does.
    fn end_child(&mut self) {
        #[cfg(test)]
        if let Some(script) = &mut self.script
            && self.run.is_some()
        {
            script.ended += 1;
        }
        self.child = None;
    }
}

fn driver(s: &App) -> &Driver {
    &Shown::peek(&s.data.github_connection).driver
}

fn quiet(s: &mut App) -> &mut Driver {
    &mut Shown::quiet(&mut s.data.github_connection).driver
}

/// Changes the connection, and marks the places that show it only when what
/// they show is another state now. Returns whether it is.
fn change<T>(s: &mut App, change: impl FnOnce(&mut Driver) -> T) -> (T, bool) {
    let driver = quiet(s);
    let before = driver.connection.state();
    let result = change(driver);
    let state = driver.connection.state();
    let changed = before != state;
    if changed {
        s.data.github_connection.state = state;
    }
    (result, changed)
}

pub(crate) fn missing_sign_in() -> State {
    State::Refused {
        code: "account_login_required".into(),
        sentence: "Sign in to CortexKit first.".into(),
    }
}

/// Whether the app may start `ck` here: only for the person's own live window,
/// never for a sample, a scene, a window a script drives, a copy started to
/// look at a build, or the setup program.
fn may_start(s: &App) -> bool {
    #[cfg(test)]
    if driver(s).script.is_some() {
        return true;
    }
    s.live.is_some()
        && s.run()
            .read_live(|| s.run().desktop(|| ()))
            .flatten()
            .is_some()
}

/// A press of one of the connection's controls, in any of its places. It
/// can only reach its action by passing the window's usual gate. Returns
/// whether it did.
pub(crate) fn press(s: &mut App, control: &str, action: Action, tx: &mut Tx) -> bool {
    if !Shown::peek(&s.data.github_connection).state.takes(action) {
        return false;
    }
    let connection = &driver(s).connection;
    let comes_to_nothing = match action {
        Action::Connect
        | Action::ConnectAgain
        | Action::LinkAccount
        | Action::Disconnect
        | Action::TryAgain => connection.busy(),
        // The program hasn't named the page yet.
        Action::OpenAgain => connection.page().is_none(),
        _ => false,
    };
    let operation = Operation {
        kind: "github.connection",
        target: "github".into(),
        choice: action.id().into(),
    };
    if comes_to_nothing || !s.allows(control, &operation, tx) {
        return false;
    }
    #[cfg(test)]
    PRESSES.with_borrow_mut(|presses| presses.push(action));
    let window = s.windows.id_of(tx.window_key());
    match action {
        Action::Connect | Action::ConnectAgain => connect(s, window, false),
        Action::LinkAccount => connect(s, window, true),
        Action::ChooseRepositories => {
            let failed = || alfonso_core::log_line!("GitHub's page didn't open");
            let opened = tx.open_url_then(INSTALLATIONS, move |_: &mut App, result, _| {
                if result.is_err() {
                    failed();
                }
            });
            if opened.is_err() {
                failed();
            }
            quiet(s).choosing = Some((window, false));
        }
        Action::TryAgain => match driver(s).connection.again() {
            Some(Again::Connect { add }) => connect(s, window, add),
            Some(Again::Disconnect) => disconnect(s),
            None => {}
        },
        Action::Disconnect => disconnect(s),
        Action::OpenAgain => {
            if let Some(page) = driver(s).connection.page().cloned() {
                open_page(&page, tx);
            }
        }
        Action::Cancel => cancel(s),
        Action::Keep => {
            change(s, |driver| driver.connection.keep());
        }
        Action::SignIn => sign_in(s, tx),
        Action::OpenSignIns => s.press_view(crate::panes::sign_ins::TITLE, tx),
        // The page opens these itself.
        Action::UseKey | Action::AskDisconnect => {}
    }
    true
}

#[cfg(test)]
thread_local! {
    static PRESSES: std::cell::RefCell<Vec<Action>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(crate) fn take_presses() -> Vec<Action> {
    PRESSES.with_borrow_mut(std::mem::take)
}

/// Starts the run a press in `window` asked for.
fn connect(s: &mut App, window: WindowId, add: bool) {
    if !may_start(s) {
        return;
    }
    let (args, _) = change(s, |driver| {
        driver.window = Some(window);
        // What a read under way says is older than this press.
        driver.reading = None;
        driver.connection.connect(add)
    });
    launch(s, args);
}

/// Starts the program of the run, and ends the one before it.
fn launch(s: &mut App, args: Vec<String>) {
    let link = link(s);
    let driver = quiet(s);
    driver.end_child();
    let number = driver.next_number();
    driver.run = Some(number);
    #[cfg(test)]
    if let Some(script) = &mut driver.script {
        script.started.push(args);
        return;
    }
    let Some((runtime, out)) = link else {
        return;
    };
    alfonso_core::log_line!("connecting GitHub: starting");
    match ck::find_the(Ck::Installed) {
        Ok(program) => driver.child = Some(program::start(&runtime, out, number, program, args)),
        Err(_) => {
            alfonso_core::log_line!("connecting GitHub: ck not found; nothing started");
            out.send(Arrived::Ended {
                number,
                started: false,
            });
        }
    }
}

/// Where a program's words go, and what runs the wait for them.
fn link(s: &App) -> Option<(tokio::runtime::Handle, Out)> {
    s.live.as_ref().map(|live| {
        (
            live.runtime.handle().clone(),
            Out(driver(s).send.clone(), live.poll_waker()),
        )
    })
}

fn cancel(s: &mut App) {
    if !driver(s).connection.connecting() {
        return;
    }
    alfonso_core::log_line!("connecting GitHub: cancelled");
    change(s, |driver| {
        driver.end_child();
        driver.run = None;
        driver.connection.cancel();
        driver.due = true;
    });
}

/// The app quits, or its last window closes: the run ends with it, at once,
/// because the process may end before any task runs again. A disconnect goes
/// on to its own end.
pub(crate) fn quitting(s: &mut App) {
    let driver = quiet(s);
    if driver.connection.connecting() {
        driver.end_child();
    }
}

/// Opens GitHub's page in the person's browser. Where that fails, the place
/// still offers to open it again.
fn open_page(page: &Secret, tx: &mut Tx) {
    let Some(address) = said::github_page(page) else {
        return;
    };
    // The error may hold the address, so only the fact is logged.
    let failed = || alfonso_core::log_line!("connecting GitHub: the browser didn't open");
    let result = tx.open_url_then(address, move |_: &mut App, result, _| {
        if result.is_err() {
            failed();
        }
    });
    if result.is_err() {
        failed();
    }
}

/// Shows Computers, where this computer gets into the person's account, with
/// the button that joins it under the keyboard. The person presses that one
/// themselves.
fn sign_in(s: &mut App, tx: &mut Tx) {
    s.press_view(crate::views::COMPUTERS_PLACE, tx);
    let pane = s
        .shown_panes(tx.window_key())
        .into_iter()
        .find_map(|(pane, kind)| (kind == Component::Computers).then_some(pane));
    if let Some(pane) = pane {
        let join = format!("computers-{pane}-desktop-join");
        tx.scroll_into_view_in(format!("computers-{pane}"), join.clone());
        crate::ui::focus_when_shown(tx, join);
    }
}

fn disconnect(s: &mut App) {
    if !may_start(s) {
        return;
    }
    let link = link(s);
    let (number, _) = change(s, |driver| {
        driver.reading = None;
        driver.connection.disconnect();
        let number = driver.next_number();
        driver.run = Some(number);
        number
    });
    #[cfg(test)]
    if let Some(script) = &mut quiet(s).script {
        script.disconnects += 1;
        return;
    }
    let Some((runtime, out)) = link else {
        return;
    };
    alfonso_core::log_line!("disconnecting GitHub: starting");
    runtime.spawn(async move {
        // It changes something, so it isn't ended when the wait is.
        let answer = ask(said::disconnect_args(), false, DISCONNECT_WAIT).await;
        alfonso_core::log_line!("disconnecting GitHub: {}", for_log(answer.as_ref()));
        out.send(Arrived::Disconnected(number, answer));
    });
}

/// What `ck` answered, or none when it took too long.
async fn ask(args: Vec<String>, reads: bool, wait: Duration) -> Option<Answer> {
    match tokio::time::timeout(wait, ck::answer(args, reads)).await {
        Ok(Ok((_, stdout))) => Some(said::answer(&stdout)),
        Ok(Err(_)) => Some(Answer::Unreadable),
        Err(_) => None,
    }
}

fn for_log(answer: Option<&Answer>) -> String {
    match answer {
        None => "no answer in time".into(),
        Some(Answer::Unreadable) => "no answer this app can read".into(),
        Some(Answer::Refused(refusal)) => format!("refused {}", name_for_log(&refusal.code)),
        Some(Answer::Standing(standing)) => match standing {
            said::Standing::NotConnected => "not connected",
            said::Standing::Connected { .. } => "connected",
            said::Standing::NeedsAttention { .. } => "needs attention",
        }
        .into(),
    }
}

/// Takes what arrived and reads the status where it may have changed.
/// Returns whether anything a page shows changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok(arrived) = driver(s).arrived.try_recv() {
        changed |= take(s, arrived, tx);
    }
    came_back(s);
    changed |= look(s);
    recheck(s, tx);
    read_status(s);
    coverage::poll(s, tx);
    changed
}

/// Has the connection and what it covers read again once the person is back
/// from choosing repositories on GitHub's page.
fn came_back(s: &mut App) {
    let Some((window, left)) = driver(s).choosing else {
        return;
    };
    let active = s.windows.has(window) && *Shown::peek(&s.windows.get(window).window_active);
    let driver = quiet(s);
    if !active {
        driver.choosing = Some((window, true));
    } else if left {
        driver.choosing = None;
        driver.due = true;
        driver.asking.all_due();
    }
}

fn take(s: &mut App, arrived: Arrived, tx: &mut Tx) -> bool {
    let now = shared_clock::now(s, tx).seconds();
    match arrived {
        Arrived::Status(number, answer) => {
            if driver(s).reading != Some(number) {
                return false;
            }
            change(s, |driver| {
                driver.reading = None;
                driver.connection.status(answer, now);
            })
            .1
        }
        Arrived::Coverage(number, rows) => coverage::take(s, number, rows, now),
        Arrived::Disconnected(number, answer) => {
            if driver(s).run != Some(number) {
                return false;
            }
            // The question was answered: it must not stand there again on the
            // next connection.
            for window in s.windows.iter_mut() {
                let open = &mut window.panes.github_connection;
                if let Some((pane, true)) = *Shown::peek(open) {
                    **open = Some((pane, false));
                }
            }
            change(s, |driver| {
                driver.run = None;
                driver.due = true;
                driver.connection.disconnected(answer, now);
                driver.asking.all_due();
            });
            true
        }
        Arrived::Ended { number, started } => {
            if driver(s).run != Some(number) {
                return false;
            }
            change(s, |driver| {
                driver.run = None;
                driver.child = None;
                driver.due = true;
                driver.connection.ended(started);
            })
            .1
        }
        Arrived::Line(number, line) => {
            if driver(s).run != Some(number) {
                return false;
            }
            log_said(&line);
            hear(s, line, tx)
        }
    }
}

fn log_said(line: &Line) {
    match line {
        Line::Event(Event::Refused(refusal)) => {
            alfonso_core::log_line!("connecting GitHub: refused {}", name_for_log(&refusal.code))
        }
        Line::Event(event) => alfonso_core::log_line!("connecting GitHub: {}", event.name()),
        Line::Unknown(_) => {
            alfonso_core::log_line!("connecting GitHub: skipped an event of a later ck")
        }
        Line::Unreadable => {
            alfonso_core::log_line!("connecting GitHub: skipped a line that can't be read")
        }
    }
}

fn hear(s: &mut App, line: Line, tx: &mut Tx) -> bool {
    let (next, changed) = change(s, |driver| driver.connection.hear(line));
    match next {
        Next::Nothing => {}
        Next::Open(page) => {
            // The press was made in that window: once it is closed, the page
            // waits for Open the page again in another.
            if let Some(window) = driver(s).window
                && s.windows.has(window)
                && !s.windows.get(window).gate.looks_only()
            {
                open_page(&page, tx);
            }
        }
        Next::Restart(args) => launch(s, args),
        Next::End => {
            alfonso_core::log_line!("connecting GitHub: ended, nothing more comes of it");
            let driver = quiet(s);
            driver.end_child();
            driver.run = None;
            driver.due = true;
        }
        Next::Connected => {
            quiet(s).asking.all_due();
            crate::panes::projects::github_connected(s);
            if let Some(window) = driver(s).window {
                open_row(s, window);
            }
        }
    }
    changed
}

/// Opens the connection's row in Sign-ins & keys, where `window`, which the
/// person pressed Connect in, shows it closed: the row says what is left to do
/// before a Fonso reads anything of GitHub.
fn open_row(s: &mut App, window: WindowId) {
    if !s.windows.has(window) {
        return;
    }
    let shown = s
        .shown_panes(window)
        .into_iter()
        .find_map(|(pane, kind)| (kind == Component::SignIns).then_some(pane));
    let open = &mut s.windows.get_mut(window).panes.github_connection;
    if let Some(pane) = shown
        && Shown::peek(open).is_none_or(|(held, _)| held != pane)
    {
        **open = Some((pane, false));
    }
}

/// The places that show the connection now.
fn places(s: &App) -> BTreeSet<Place> {
    let mut places = BTreeSet::new();
    if !may_start(s) {
        return places;
    }
    for window in s.windows.ids() {
        let number = s.windows.number(window);
        if s.shown_panes(window)
            .iter()
            .any(|(_, component)| *component == Component::SignIns)
        {
            places.insert(Place::SignIns(number));
        }
        match crate::panes::projects::shows_github(s, window) {
            Some(crate::panes::projects::ShowsGithub::Form) => {
                places.insert(Place::NewProject(number));
            }
            Some(crate::panes::projects::ShowsGithub::Project) => {
                places.insert(Place::Project(number));
            }
            None => {}
        }
    }
    places
}

/// Notices a place coming into sight, which makes the status worth reading.
/// After none was, it also puts away what went wrong before.
fn look(s: &mut App) -> bool {
    let now = places(s);
    let seen = &driver(s).seen;
    if *seen == now {
        return false;
    }
    let (came, visit) = (!now.is_subset(seen), seen.is_empty());
    change(s, |driver| {
        driver.due |= came;
        if visit {
            driver.connection.visit();
        }
        driver.seen = now;
    })
    .1
}

/// A connection reported broken is asked about once more after half a
/// minute, before a page says so.
fn recheck(s: &mut App, tx: &mut Tx) {
    let now = shared_clock::now(s, tx).seconds();
    let driver = quiet(s);
    let Some(at) = driver.connection.recheck_at() else {
        return;
    };
    if driver.seen.is_empty() || driver.reading.is_some() {
        return;
    }
    if now >= at {
        driver.due = true;
    } else {
        tx.wake_after(Duration::from_secs_f64(at - now));
    }
}

/// Asks `ck` how the connection stands, when that is due and a place shows
/// it. While a program of a press works, its end asks.
fn read_status(s: &mut App) {
    let held = driver(s);
    if !held.due
        || held.seen.is_empty()
        || held.reading.is_some()
        || held.connection.busy()
        || !may_start(s)
    {
        return;
    }
    let link = link(s);
    let driver = quiet(s);
    driver.due = false;
    let number = driver.next_number();
    driver.reading = Some(number);
    #[cfg(test)]
    if let Some(script) = &mut driver.script {
        script.status_reads += 1;
        if let Some(answer) = script.statuses.pop_front() {
            let answer = Some(said::answer(answer.as_bytes()));
            let _ = driver.send.send(Arrived::Status(number, answer));
        }
        return;
    }
    let Some((runtime, out)) = link else {
        return;
    };
    runtime.spawn(async move {
        let answer = ask(said::status_args(), true, STATUS_WAIT).await;
        alfonso_core::log_line!("GitHub's status: {}", for_log(answer.as_ref()));
        out.send(Arrived::Status(number, answer));
    });
}

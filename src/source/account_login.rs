//! Puts this computer into the account the app is in, by one run of the
//! installed `ck account login --pair --json`, and asks `ck account status
//! --json` which account this computer is in. What both print is read in
//! `alfonso_core::account_login`, and what the page says of it is core's
//! `panes::computers::add_here`.
//!
//! One run at a time goes on in the whole app, and every window shows it.
//! Only a press the input gate let through starts one: the card's own, or the
//! one that began the app's sign-in and was for this computer, too. The poll
//! here can repeat that same authorised run after a temporary refusal. The link, the phrase
//! and the code go to the screen and the browser, and the app's sign-in to
//! the program's input, never into the log.

use std::future::{Future, poll_fn};
use std::pin::{Pin, pin};
use std::process::Stdio;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use alfonso_core::account_login::{
    self as said, Event, JoinRequest, JoinState, Line, Method, Refusal, Retry, Secret, Standing,
};
use alfonso_core::doctor::inputs::StdinLine;
use alfonso_core::model::Source;
use alfonso_core::panes::computers::add_here::with_sign_in::{self, Follows, Turn};
use alfonso_core::panes::computers::add_here::{App as AppSide, Next, Run};
use alfonso_core::panes::computers::desktop::Way;
use alfonso_core::setup::inputs::Ck;
use rune::{Tx, Waker};
use tokio::io::{AsyncWrite, BufReader};
use tokio::runtime::Handle;

use super::ck;
use super::doctor::line::{Line as Bounded, Lines};
use crate::shared_clock;
use crate::shown::Shown;
use crate::state::{App, WindowId};
use crate::views::Component;

mod methods;

#[cfg(test)]
tests_in! { source: mod tests; }

/// How long the app waits for the status, which may ask the account service.
const STATUS_WAIT: Duration = Duration::from_secs(30);
const STATUS_EVERY: f64 = 30.;
/// A resume is refused while the vault finishes the request on its own.
const BUSY_FOR: f64 = 90.;
/// How long, and how often, Connected Devices is asked for its list again
/// after this computer was added: it learns of it some seconds later.
const SETTLE: f64 = 30.;
const SETTLE_EVERY: f64 = 0.5;
const RETRY_DELAY: Duration = Duration::from_secs(5);
const RETRY_FOR: Duration = Duration::from_secs(60);
const SIGN_IN_FOR: Duration = Duration::from_secs(5 * 60);
const VAULT_REPEATS: u8 = 3;

/// What the two programs said, on its way to the window. The number names
/// the run or the read, so a late answer of an earlier one changes nothing.
enum Arrived {
    Line(u64, Line),
    /// The run's program ended with this exit code, or never started.
    Ended(u64, Option<i32>),
    Status(u64, Option<Standing>),
    Methods(u64, methods::Checked),
    /// The app's own request to join has waited its whole time for the run.
    /// This only wakes the window, whose poll reads the clock itself.
    Waited,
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

/// The program of a run. It can be ended from any thread and at once, which
/// the app's quit needs: nothing runs after it that could. Dropping this
/// ends it too.
struct Child(Arc<Mutex<Held>>);

#[derive(Default)]
struct Held {
    /// The run is to end, even if the program hasn't started yet.
    ended: bool,
    child: Option<tokio::process::Child>,
}

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Child {
    fn drop(&mut self) {
        let mut held = lock(&self.0);
        held.ended = true;
        if let Some(child) = &mut held.child {
            // Fails only for a program that has ended already.
            let _ = child.start_kill();
        }
    }
}

type Input = Arc<Mutex<Option<StdinLine>>>;

/// Starts `program` with `args`: the one place the app starts a run from.
///
/// `first_line` is written to the program's input, which then closes; with none the
/// input is empty. A `ck` (CortexKit's command-line program) that takes the app's
/// own fresh sign-in gets it there, never as an argument, which other programs can
/// read. The writer borrows the same buffer as the driver, without copying it.
fn start(
    runtime: &Handle,
    out: Out,
    number: u64,
    program: String,
    args: Vec<String>,
    first_line: Option<Input>,
) -> Child {
    let held = Arc::new(Mutex::new(Held::default()));
    let child = Child(held.clone());
    runtime.spawn(async move {
        let exit = follow(&held, &out, number, &program, args, first_line).await;
        alfonso_core::log_line!("account login: ck ended (exit {exit:?})");
        out.send(Arrived::Ended(number, exit));
    });
    child
}

async fn follow(
    held: &Mutex<Held>,
    out: &Out,
    number: u64,
    program: &str,
    args: Vec<String>,
    first_line: Option<Input>,
) -> Option<i32> {
    let mut command = ck::command(program, args);
    command
        .stdin(if first_line.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    let (stdin, stdout) = {
        let mut held = lock(held);
        if held.ended {
            return None;
        }
        match ck::spawn(&mut command) {
            Ok(mut child) => {
                let pipes = (child.stdin.take(), child.stdout.take());
                held.child = Some(child);
                pipes
            }
            Err(error) => {
                alfonso_core::log_line!("account login: ck could not start: {}", error.kind());
                return None;
            }
        }
    };
    if let (Some(mut stdin), Some(line)) = (stdin, first_line) {
        let mut written = 0;
        let _ = poll_fn(|cx| {
            // Hold the lock only while polling a write. Cancel and expiry can
            // wipe the buffer even if the child has stopped reading its pipe.
            let line = lock(&line);
            let Some(line) = line.as_ref() else {
                return std::task::Poll::Ready(Ok(()));
            };
            while written < line.as_bytes().len() {
                let count = std::task::ready!(
                    Pin::new(&mut stdin).poll_write(cx, &line.as_bytes()[written..])
                )?;
                if count == 0 {
                    return std::task::Poll::Ready(Err(std::io::ErrorKind::WriteZero.into()));
                }
                written += count;
            }
            std::task::Poll::Ready(Ok::<_, std::io::Error>(()))
        })
        .await;
    }
    if let Some(stdout) = stdout {
        let mut lines = Lines::new(BufReader::new(stdout));
        loop {
            match lines.next().await {
                Ok(Bounded::Bytes(bytes)) => out.send(Arrived::Line(number, said::line(bytes))),
                Ok(Bounded::Oversize) => {
                    alfonso_core::log_line!("account login: skipped a line over 4 MiB");
                }
                Ok(Bounded::Eof) | Err(_) => break,
            }
        }
    }
    // The program stays where it can be ended while this waits for it, so
    // each look takes the lock anew.
    poll_fn(|context| {
        let mut held = lock(held);
        let child = held.child.as_mut().expect("the program was started above");
        let mut wait = pin!(child.wait());
        wait.as_mut().poll(context)
    })
    .await
    .ok()
    .and_then(|status| status.code())
}

/// The run the card shows, and what only the app needs to know of it.
struct Running {
    number: u64,
    /// The window of the press, for which the page opens.
    window: WindowId,
    run: Run,
    /// The app's own request to join, for a run that got its sign-in.
    turn: Option<Turn>,
    /// The app is still joining with that sign-in. Until it is in, the run
    /// doesn't end for the app being in no account.
    app_joins: bool,
    sign_in: Option<SignIn>,
    retry: Option<PendingRetry>,
    ended: bool,
}

/// The buffer may be borrowed by a child writer. Dropping its owner still
/// wipes it immediately rather than waiting for that task to run again.
struct SignIn {
    line: Input,
    way: Way,
    expires: Instant,
    retry_until: Option<Instant>,
    vault_repeats: u8,
}

impl Drop for SignIn {
    fn drop(&mut self) {
        *lock(&self.line) = None;
    }
}

struct PendingRetry {
    at: Instant,
    until: Instant,
    reason: Retry,
    refusal: Refusal,
}

/// What the last poll saw, to notice what changed.
#[derive(Default)]
struct Seen {
    /// A window shows the Computers page.
    shown: bool,
    /// The active window, while it shows the Computers page.
    active: Option<WindowId>,
    account: Option<String>,
    /// This computer's name in Connected Devices.
    name: Option<String>,
}

/// The time Connected Devices is given to learn of this computer.
struct Settling {
    until: f64,
    asked: Option<f64>,
}

pub(crate) struct Driver {
    send: Sender<Arrived>,
    arrived: Receiver<Arrived>,
    numbers: u64,
    /// Which account this computer is in, none while it isn't known.
    here: Option<Standing>,
    /// The status read under way.
    reading: Option<u64>,
    /// The status is to be read again.
    due: bool,
    /// The next read of a saved request, on the clock all windows share.
    next_status: Option<f64>,
    /// The vault said it was already finishing this request.
    busy_until: Option<f64>,
    running: Option<Running>,
    child: Option<Child>,
    /// Cancel sends a kill signal, but this stays held until the child exits.
    process: Option<u64>,
    /// Start over authorises a new run, which must wait for the old one to exit.
    restart: Option<Vec<String>>,
    methods: methods::Probe,
    /// The person is asked how to sign in.
    pub(crate) choosing: bool,
    /// The person pressed Not now. It lasts as long as the app runs.
    pub(crate) folded: bool,
    /// The look-only window in which a press started nothing.
    pub(crate) looked_only: Option<WindowId>,
    /// The card took the keyboard once after the app's own sign-in.
    pub(crate) took_keyboard: bool,
    seen: Seen,
    settling: Option<Settling>,
    #[cfg(test)]
    pub(crate) script: Option<Script>,
}

impl Default for Driver {
    fn default() -> Self {
        let (send, arrived) = channel();
        Self {
            send,
            arrived,
            numbers: 0,
            here: None,
            reading: None,
            due: false,
            next_status: None,
            busy_until: None,
            running: None,
            child: None,
            process: None,
            restart: None,
            methods: methods::Probe::default(),
            choosing: false,
            folded: false,
            looked_only: None,
            took_keyboard: false,
            seen: Seen::default(),
            settling: None,
            #[cfg(test)]
            script: None,
        }
    }
}

/// What a window test plays in place of `ck`, and what the app asked of it.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Script {
    /// The answers of the status reads in order. Once they run out, a read
    /// stays unanswered.
    pub(crate) statuses: std::collections::VecDeque<(Option<i32>, &'static str)>,
    pub(crate) memberships: std::collections::VecDeque<Result<Vec<u8>, subc_client_rs::CallError>>,
    pub(crate) status_reads: usize,
    pub(crate) methods: Option<&'static str>,
    /// The arguments of every run started.
    pub(crate) started: Vec<Vec<String>>,
    /// The line each run started with the app's own sign-in got.
    pub(crate) given: Vec<Input>,
    /// How many runs the app ended.
    pub(crate) ended: usize,
}

impl Driver {
    /// Which account this computer is in, none while it isn't known.
    pub(crate) fn here(&self) -> Option<&Standing> {
        self.here.as_ref()
    }

    pub(crate) fn run(&self) -> Option<&Run> {
        self.running.as_ref().map(|running| &running.run)
    }

    pub(crate) fn email_offer(&self) -> Option<bool> {
        self.methods.offered
    }

    pub(crate) fn picture_email(&mut self, offered: bool) {
        self.methods.offered = Some(offered);
    }

    pub(crate) fn busy(&self) -> bool {
        self.busy_until.is_some()
    }

    /// Whether Connected Devices is still to learn of this computer.
    pub(crate) fn settling(&self) -> bool {
        self.settling.is_some()
    }

    /// A state for a picture, with no program behind it.
    pub(crate) fn pictured(here: Option<Standing>, run: Option<(WindowId, Run)>) -> Self {
        Self {
            here,
            methods: methods::Probe {
                offered: Some(false),
                ..methods::Probe::default()
            },
            running: run.map(|(window, run)| Running {
                number: 0,
                window,
                run,
                turn: None,
                app_joins: false,
                sign_in: None,
                retry: None,
                ended: true,
            }),
            ..Self::default()
        }
    }

    fn end_child(&mut self) {
        #[cfg(test)]
        if let Some(script) = &mut self.script
            && self
                .running
                .as_ref()
                .is_some_and(|running| self.process == Some(running.number))
        {
            script.ended += 1;
        }
        // Dropping it ends the program.
        self.child = None;
    }

    /// Ends the run and forgets it, as Cancel does. What the account service
    /// already took goes on with the next run.
    fn forget_run(&mut self) {
        self.end_child();
        self.restart = None;
        self.running = None;
        self.due = true;
    }

    fn next_number(&mut self) -> u64 {
        self.numbers += 1;
        self.numbers
    }

    /// Delivers what a program would have said, for the newest run.
    #[cfg(test)]
    pub(crate) fn say(&self, output: &str) {
        let number = self.running.as_ref().expect("a run").number;
        for text in output.lines() {
            let _ = self
                .send
                .send(Arrived::Line(number, said::line(text.as_bytes())));
        }
    }

    #[cfg(test)]
    pub(crate) fn exit(&self, code: Option<i32>) {
        let number = self.process.expect("a program to exit");
        let _ = self.send.send(Arrived::Ended(number, code));
    }
}

/// Whether the app may start `ck` here: only for the person's own live
/// window, never for a sample, a scene, a window a script drives, a copy
/// started to look at a build, or the setup program.
fn may_start(s: &App) -> bool {
    #[cfg(test)]
    if s.panes.computers.add_here.script.is_some() {
        return true;
    }
    s.live.is_some()
        && s.run()
            .read_live(|| s.run().desktop(|| ()))
            .flatten()
            .is_some()
}

/// Starts the run that a press in `window` asked for, once the input gate
/// let it through. Whether it may begin at all is [`may_begin`]'s, asked
/// before the press is spent.
pub(crate) fn begin(s: &mut App, window: WindowId, account: &str, way: Way, method: Method) {
    alfonso_core::log_line!("account login: starting, by {}", method.argument());
    launch(
        s,
        window,
        Run::new(account, way),
        said::login_args(method, account),
        None,
    );
}

/// Shows the code of the saved request after its own press at the input gate.
pub(crate) fn resume(s: &mut App, window: WindowId, account: &str) {
    alfonso_core::log_line!("account login: resuming to show the code");
    // A read already in flight saw the request before the resume. If the
    // resume is refused, ask anew rather than waiting on that old answer.
    s.panes.computers.add_here.reading = None;
    launch(
        s,
        window,
        Run::resume(account),
        said::resume_args(account),
        None,
    );
}

/// Starts the run that adds this computer with the app's own finished
/// sign-in, which was by `way` and which `line` holds. The press that began
/// that sign-in was for both. Says whether it started: it doesn't where
/// another run goes on, or where this computer is no longer known to be in
/// no account.
pub(crate) fn begin_with_sign_in(
    s: &mut App,
    window: WindowId,
    account: &str,
    way: Way,
    line: StdinLine,
) -> bool {
    if !s
        .panes
        .computers
        .add_here
        .here()
        .is_some_and(Standing::can_join)
        || !may_begin(s)
    {
        return false;
    }
    alfonso_core::log_line!("account login: starting, with the app's own sign-in");
    let now = crate::gate::now(s);
    let email_offered = s.panes.computers.add_here.email_offer() == Some(true);
    let run = Run::with_sign_in(account, way, email_offered);
    let args = said::signed_in_args(run.method());
    launch(
        s,
        window,
        run,
        args,
        Some(SignIn {
            line: Arc::new(Mutex::new(Some(line))),
            way,
            expires: now + SIGN_IN_FOR,
            retry_until: None,
            vault_repeats: 0,
        }),
    );
    true
}

/// Starts a new operation rather than another attempt under the same press.
fn launch(s: &mut App, window: WindowId, run: Run, args: Vec<String>, sign_in: Option<SignIn>) {
    let turn = sign_in.is_some().then(|| Turn::after(crate::gate::now(s)));
    let driver = &mut s.panes.computers.add_here;
    driver.running = Some(Running {
        number: 0,
        window,
        run,
        turn,
        app_joins: turn.is_some(),
        sign_in,
        retry: None,
        ended: false,
    });
    driver.choosing = false;
    driver.looked_only = None;
    driver.settling = None;
    if driver.process.is_some() {
        debug_assert!(turn.is_none(), "only Start over waits for a previous run");
        driver.restart = Some(args);
    } else {
        launch_program(s, args, turn.is_some());
    }
}

fn launch_program(s: &mut App, args: Vec<String>, wake_for_join: bool) {
    let link = s
        .live
        .as_ref()
        .map(|live| (live.runtime.handle().clone(), live.poll_waker()));
    let driver = &mut s.panes.computers.add_here;
    debug_assert!(driver.process.is_none());
    let number = driver.next_number();
    let running = driver.running.as_mut().expect("a run to launch");
    running.number = number;
    running.ended = false;
    driver.process = Some(number);
    let sign_in = running.sign_in.as_ref().map(|sign_in| sign_in.line.clone());
    #[cfg(test)]
    if let Some(script) = &mut driver.script {
        script.started.push(args);
        script.given.extend(sign_in);
        return;
    }
    let Some((runtime, waker)) = link else {
        return;
    };
    let out = Out(driver.send.clone(), waker);
    if wake_for_join {
        let out = out.clone();
        runtime.spawn(async move {
            tokio::time::sleep(with_sign_in::WAIT).await;
            out.send(Arrived::Waited);
        });
    }
    match ck::find_the(Ck::Installed) {
        Ok(program) => {
            driver.child = Some(start(&runtime, out, number, program, args, sign_in));
        }
        Err(_) => {
            alfonso_core::log_line!("account login: ck not found; nothing started");
            out.send(Arrived::Ended(number, None));
        }
    }
}

/// Whether a press may start a run now: none goes on, and this app starts
/// programs at all.
pub(crate) fn may_begin(s: &App) -> bool {
    let driver = &s.panes.computers.add_here;
    may_start(s) && driver.process.is_none() && !driver.run().is_some_and(Run::running)
}

/// The account a new press may use the remembered line for, never a guess
/// based on the computer's status or the method the app signed in with.
pub(crate) fn retry_account(s: &App) -> Option<String> {
    let account = s.panes.computers.account.account_id()?;
    let running = s.panes.computers.add_here.running.as_ref()?;
    let sign_in = running.sign_in.as_ref()?;
    (running.run.account() == account
        && running.ended
        && crate::gate::now(s) < sign_in.expires
        && may_begin(s))
    .then(|| account.to_owned())
}

/// The caller has passed the press through the gate for this exact account.
pub(crate) fn retry_signed_in(s: &mut App, window: WindowId, account: &str) {
    if retry_account(s).as_deref() != Some(account) {
        return;
    }
    let email_offered = s.panes.computers.add_here.email_offer() == Some(true);
    let running = s
        .panes
        .computers
        .add_here
        .running
        .as_mut()
        .expect("a failed run");
    let sign_in = running.sign_in.as_mut().expect("a retained sign-in");
    sign_in.retry_until = None;
    let way = sign_in.way;
    running.window = window;
    running.run = Run::with_sign_in(account, way, email_offered);
    let args = said::signed_in_args(running.run.method());
    launch_program(s, args, false);
}

/// Cancel: ends the run, or the question how to sign in.
pub(crate) fn cancel(s: &mut App) {
    let driver = &mut s.panes.computers.add_here;
    if driver.run().is_some_and(Run::running) {
        alfonso_core::log_line!("account login: cancelled");
        driver.forget_run();
    }
    if let Some(running) = &mut driver.running {
        running.sign_in = None;
    }
    driver.choosing = false;
}

/// Another app sign-in can start before it names its account. Stop using
/// the old sign-in without ending a request already waiting for approval.
pub(crate) fn retire_sign_in(s: &mut App) {
    let driver = &mut Shown::quiet(&mut s.panes.computers).add_here;
    if let Some(running) = &mut driver.running {
        running.sign_in = None;
        if running.retry.is_some() {
            s.panes.computers.add_here.forget_run();
        }
    }
}

/// The app quits, or its last window closes: the run ends with it, at once,
/// because the process may end before any task runs again. Its request can
/// be gone on with later.
pub(crate) fn quitting(s: &mut App) {
    s.panes.computers.add_here.forget_run();
}

/// Opens the run's page in the person's browser. Where the browser doesn't
/// open, the card says on which computer to open the link by hand.
pub(crate) fn open_page(s: &mut App, page: &Secret, tx: &mut Tx) {
    let Some(address) = said::account_page(page) else {
        return;
    };
    let number = s
        .panes
        .computers
        .add_here
        .running
        .as_ref()
        .map(|running| running.number);
    if let Some(running) = &mut s.panes.computers.add_here.running {
        running.run.page_opened();
    }
    let result = tx.open_url_then(address, move |s: &mut App, result, _| {
        if result.is_err() {
            by_hand(s, number);
        }
    });
    if result.is_err() {
        by_hand(s, number);
    }
}

fn by_hand(s: &mut App, number: Option<u64>) {
    // The error may hold the address, so only the fact is logged.
    alfonso_core::log_line!("account login: the browser didn't open");
    if let Some(running) = &mut s.panes.computers.add_here.running
        && Some(running.number) == number
    {
        running.run.not_opened();
    }
}

/// The person took the link to open it themselves.
pub(crate) fn link_copied(s: &mut App) {
    if let Some(running) = &mut s.panes.computers.add_here.running {
        running.run.opens_by_hand();
    }
}

/// Takes what arrived, reads the status where it may have changed, and asks
/// Connected Devices again while it is still to learn of this computer.
/// Returns whether anything the page shows changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let mut changed = follow_account(s);
    while let Ok(arrived) = s.panes.computers.add_here.arrived.try_recv() {
        changed |= take(s, arrived, tx);
    }
    changed |= give_turn(s);
    changed |= follow_account(s);
    start_restart(s);
    changed |= retry_due(s, tx);
    changed |= look(s);
    changed |= expire_busy(s, tx);
    read_status(s, tx);
    changed | settle(s, tx)
}

fn take(s: &mut App, arrived: Arrived, tx: &mut Tx) -> bool {
    match arrived {
        Arrived::Waited => false,
        Arrived::Status(number, standing) => take_status(s, tx, number, standing),
        Arrived::Methods(number, checked) => methods::take(s, number, checked),
        Arrived::Ended(number, exit) => {
            let driver = &mut Shown::quiet(&mut s.panes.computers).add_here;
            if driver.process != Some(number) {
                return false;
            }
            driver.process = None;
            driver.child = None;
            let Some(running) = current(s, number) else {
                return false;
            };
            running.ended = true;
            if running.retry.is_some() {
                return false;
            }
            // A run that said how it ended has been followed up already.
            let silent = running.run.running();
            running.run.ended(exit);
            if silent {
                after_run(s, tx);
            }
            silent
        }
        Arrived::Line(number, line) => {
            match &line {
                Line::Event(said::Event::Refused(refusal)) => alfonso_core::log_line!(
                    "account login: refused {}",
                    said::refusal_for_log(&refusal.code)
                ),
                Line::Event(event) => alfonso_core::log_line!("account login: {}", event.name()),
                Line::Unknown(_) => {
                    alfonso_core::log_line!("account login: skipped an unknown event")
                }
                Line::Unreadable => {
                    alfonso_core::log_line!("account login: skipped a line that can't be read")
                }
            }
            if let Line::Event(Event::Refused(refusal)) = &line
                && wait_to_retry(s, number, refusal)
            {
                return true;
            }
            let now_ms = s.app_clock_ms();
            let Some(running) = current(s, number) else {
                return false;
            };
            if running.retry.is_some() {
                // A refusal is terminal; wait for its process to exit before
                // another attempt can take the same sign-in.
                return false;
            }
            if matches!(line, Line::Event(Event::Link { .. })) {
                running.sign_in = None;
            }
            let next = running.run.hear(line, now_ms);
            let (over, window) = (!running.run.running(), running.window);
            match next {
                Next::Nothing => {}
                Next::End => {
                    alfonso_core::log_line!(
                        "account login: the link isn't the account service's; ended"
                    );
                    s.panes.computers.add_here.child = None;
                }
                Next::ReadStatus { busy } => {
                    let now = shared_clock::now(s, tx).seconds();
                    let driver = &mut s.panes.computers.add_here;
                    driver.forget_run();
                    driver.busy_until = busy.then_some(now + BUSY_FOR);
                    return true;
                }
                Next::Open(page) => {
                    // The press was made in that window: once it is closed,
                    // the page waits for a press of its own.
                    if s.windows.has(window) && !s.windows.get(window).gate.looks_only() {
                        open_page(s, &page, tx);
                    } else if let Some(running) = current(s, number) {
                        running.run.not_opened();
                    }
                }
            }
            if over {
                after_run(s, tx);
            }
            true
        }
    }
}

fn start_restart(s: &mut App) {
    let may_start = may_start(s);
    let driver = &mut Shown::quiet(&mut s.panes.computers).add_here;
    if driver.process.is_none()
        && let Some(args) = driver.restart.take()
    {
        let window = driver
            .running
            .as_ref()
            .expect("an authorised restart")
            .window;
        if may_start && s.windows.has(window) && !s.windows.get(window).gate.looks_only() {
            launch_program(s, args, false);
        } else {
            s.panes.computers.add_here.forget_run();
        }
    }
}

fn wait_to_retry(s: &mut App, number: u64, refusal: &Refusal) -> bool {
    let now = crate::gate::now(s);
    let Some(running) = current(s, number) else {
        return false;
    };
    if running.retry.is_some() || !running.run.running() {
        return false;
    }
    let Some(reason) = refusal.retry() else {
        running.sign_in = None;
        return false;
    };
    let Some(sign_in) = &mut running.sign_in else {
        return false;
    };
    let until = (*sign_in.retry_until.get_or_insert(now + RETRY_FOR)).min(sign_in.expires);
    if reason == Retry::Vault && sign_in.vault_repeats >= VAULT_REPEATS {
        running.run.vault_exhausted();
        return false;
    }
    if now >= until {
        return false;
    }
    running.retry = Some(PendingRetry {
        at: now + RETRY_DELAY,
        until,
        reason,
        refusal: refusal.clone(),
    });
    running.run.wait_to_retry(reason);
    true
}

fn retry_due(s: &mut App, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let may_start = may_start(s);
    let account = &s.panes.computers.account;
    let knows_account =
        AppSide::of(account.joining(None).as_ref(), account.account_id()) != AppSide::In(None);
    let driver = &mut Shown::quiet(&mut s.panes.computers).add_here;
    let Some(running) = &mut driver.running else {
        return false;
    };
    if let Some(sign_in) = &running.sign_in {
        if now >= sign_in.expires {
            running.sign_in = None;
        } else {
            tx.wake_after(sign_in.expires - now);
        }
    }
    let Some(retry) = &running.retry else {
        return false;
    };
    if now >= retry.until || !may_start {
        let refusal = running.retry.take().expect("a pending retry").refusal;
        let now_ms = s.app_clock_ms();
        let driver = &mut s.panes.computers.add_here;
        let running = driver.running.as_mut().expect("an unfinished run");
        running
            .run
            .hear(Line::Event(Event::Refused(refusal)), now_ms);
        after_run(s, tx);
        return true;
    }
    if now < retry.at || !running.ended || !knows_account {
        let wake = if running.ended && knows_account {
            retry.at.min(retry.until)
        } else {
            retry.until
        };
        tx.wake_after(wake - now);
        return false;
    }
    let driver = &mut s.panes.computers.add_here;
    let email_offered = driver.email_offer() == Some(true);
    let running = driver.running.as_mut().expect("an unfinished run");
    let retry = running.retry.take().expect("a pending retry");
    let sign_in = running.sign_in.as_mut().expect("an unexpired sign-in");
    if retry.reason == Retry::Vault {
        sign_in.vault_repeats += 1;
    }
    let way = sign_in.way;
    running.run = Run::with_sign_in(running.run.account(), way, email_offered);
    running.run.wait_to_retry(retry.reason);
    let args = said::signed_in_args(running.run.method());
    launch_program(s, args, false);
    true
}

fn saved_request(here: Option<&Standing>) -> Option<&JoinRequest> {
    match here {
        Some(Standing::Joining(request)) if request.state != JoinState::Cancelled => Some(request),
        _ => None,
    }
}

fn take_status(s: &mut App, tx: &Tx, number: u64, standing: Option<Standing>) -> bool {
    let driver = &mut Shown::quiet(&mut s.panes.computers).add_here;
    if driver.reading != Some(number) {
        return false;
    }
    driver.reading = None;
    let before = saved_request(driver.here());
    let after = saved_request(standing.as_ref());
    let retry = after.is_some() || standing.is_none();
    let now = (before.is_some() || retry).then(|| shared_clock::now(s, tx).seconds());
    let driver = &mut Shown::quiet(&mut s.panes.computers).add_here;
    driver.next_status = now.filter(|_| retry).map(|now| now + STATUS_EVERY);
    if driver.here == standing {
        return false;
    }
    let before = saved_request(driver.here());
    let same_request = before.zip(after).is_some_and(|(before, after)| {
        before.account_id == after.account_id && before.state == after.state
    });
    let joined = match (&standing, before) {
        (Some(Standing::In(account)), Some(request)) => *account == request.account_id,
        _ => false,
    };
    let driver = &mut s.panes.computers.add_here;
    driver.here = standing;
    if !same_request {
        driver.busy_until = None;
    }
    if joined && let Some(now) = now {
        driver.settling = Some(Settling {
            until: now + SETTLE,
            asked: Some(now),
        });
        Shown::quiet(&mut s.data.computers).ask_now();
    }
    true
}

/// Lets the app's own request to join go once the run that got its sign-in
/// has had its turn, and ends such a run where the page has nothing to show
/// of it.
fn give_turn(s: &mut App) -> bool {
    let now = crate::gate::now(s);
    // Looking at a run that goes on writes nothing the page shows.
    let driver = &mut Shown::quiet(&mut s.panes.computers).add_here;
    let Some(running) = &mut driver.running else {
        return false;
    };
    let Some(turn) = &mut running.turn else {
        return false;
    };
    let Follows { join, end_run } = turn.look(&running.run, now);
    if end_run {
        s.panes.computers.add_here.forget_run();
    }
    if join {
        super::desktop_account::join_held(s);
    }
    join || end_run
}

fn current(s: &mut App, number: u64) -> Option<&mut Running> {
    s.panes
        .computers
        .add_here
        .running
        .as_mut()
        .filter(|running| running.number == number)
}

/// The run came to an end: this computer may be in the account now.
fn after_run(s: &mut App, tx: &Tx) {
    let now = shared_clock::now(s, tx).seconds();
    let driver = &mut s.panes.computers.add_here;
    driver.due = true;
    if let Some(run) = driver.run()
        && run.done_with_sign_in()
    {
        // It counts at once, before `ck` was asked again: the page would
        // offer to add this computer in between. An answer still under way
        // was asked for before the run.
        driver.here = Some(Standing::In(run.account().to_owned()));
        driver.reading = None;
        if let Some(running) = &mut driver.running {
            running.sign_in = None;
        }
    }
    if driver.run().is_some_and(Run::done) && driver.settling.is_none() {
        driver.settling = Some(Settling {
            until: now + SETTLE,
            asked: None,
        });
    }
}

/// The app left the account a run was for, or is in another one: that run
/// and what the person chose on the card go. A run that got the app's own
/// sign-in stays while the app itself still joins with it. One that shows
/// the code of a request stays, too: the request was made in a terminal or
/// by an app that has left the account since, and names its account itself.
fn follow_account(s: &mut App) -> bool {
    let account = &s.panes.computers.account;
    let joining = account.joining(None);
    let app = AppSide::of(joining.as_ref(), account.account_id());
    let out = app == AppSide::Out;
    let (run_ends, choice_ends) = match app {
        AppSide::In(None) => return false,
        AppSide::In(Some(id)) => {
            let id = id.to_owned();
            let driver = &mut Shown::quiet(&mut s.panes.computers).add_here;
            let other = driver.running.as_mut().is_some_and(|running| {
                running.app_joins = false;
                running.run.account() != id
            });
            (other, other)
        }
        AppSide::Out | AppSide::Between => {
            let driver = &s.panes.computers.add_here;
            let ends = |running: &Running| !running.run.is_resume() && (out || !running.app_joins);
            (
                driver.running.as_ref().is_some_and(ends),
                driver.choosing || driver.folded,
            )
        }
    };
    let gone = run_ends || choice_ends;
    if gone {
        let driver = &mut s.panes.computers.add_here;
        if run_ends {
            driver.forget_run();
        }
        driver.choosing = false;
        driver.folded = false;
        driver.settling = None;
        driver.busy_until = None;
    }
    if out && s.panes.computers.add_here.took_keyboard {
        Shown::quiet(&mut s.panes.computers).add_here.took_keyboard = false;
    }
    gone
}

/// The windows that show the Computers page.
fn showing(s: &App) -> Vec<WindowId> {
    if s.model.source != Source::Live {
        return Vec::new();
    }
    s.windows
        .ids()
        .into_iter()
        .filter(|&window| {
            s.shown_panes(window)
                .iter()
                .any(|(_, component)| *component == Component::Computers)
        })
        .collect()
}

/// Notices what makes the status worth reading again: the page coming into
/// sight, the person coming back to it, the app's own account changing, or
/// Connected Devices reporting another name for this computer. A visit
/// also puts away how the last run ended.
fn look(s: &mut App) -> bool {
    let showing = showing(s);
    let active = showing
        .iter()
        .copied()
        .find(|&window| *s.windows.get(window).window_active);
    let account = s.panes.computers.account.account_id().map(str::to_owned);
    let name = s
        .data
        .computers
        .inventory
        .as_ref()
        .and_then(|inventory| inventory.name.clone());
    let driver = &mut Shown::quiet(&mut s.panes.computers).add_here;
    let seen = &driver.seen;
    let visit = !showing.is_empty() && !seen.shown;
    let came_back = active.is_some() && active != seen.active;
    // A reply requested before the account changed cannot describe its successor.
    if account != seen.account {
        driver.reading = None;
    }
    if visit || came_back || account != seen.account || name != seen.name {
        driver.due = true;
    }
    let over = driver
        .run()
        .is_some_and(|run| !run.running() && !run.failed_with_sign_in());
    let revisit = visit && (over || driver.run().is_none()) && driver.methods.offered.is_some();
    if revisit {
        // The card stands at once, with what the last look found; what this
        // visit's own look finds counts from the next one.
        let known = driver.methods.checked.as_ref().map(|checked| checked.email);
        driver.methods.offered = known.or(driver.methods.offered);
    }
    driver.seen = Seen {
        shown: !showing.is_empty(),
        active,
        account,
        name,
    };
    if !visit || !(over || driver.looked_only.is_some() || revisit) {
        return false;
    }
    let driver = &mut s.panes.computers.add_here;
    if over {
        driver.running = None;
    }
    driver.looked_only = None;
    true
}

/// Asks `ck` which account this computer is in, when that is due and the
/// page is in sight. While a run goes on, its end asks.
fn read_status(s: &mut App, tx: &mut Tx) {
    let driver = &s.panes.computers.add_here;
    if !driver.seen.shown || driver.run().is_some_and(Run::running) || !may_start(s) {
        return;
    }
    if !driver.due {
        let Some(next) = driver.next_status else {
            return;
        };
        let now = shared_clock::now(s, tx);
        if now.seconds() < next {
            tx.wake_at(now.wake(next));
            return;
        }
    }
    let reading = driver.reading.is_some();
    if !reading || driver.methods.offered.is_none() {
        methods::read(s);
    }
    if reading {
        return;
    }
    let link = s.live.as_ref().map(|live| {
        (
            live.runtime.handle().clone(),
            live.poll_waker(),
            live.here_conn(),
        )
    });
    let app_account = s.panes.computers.account.account_id().map(str::to_owned);
    let driver = &mut Shown::quiet(&mut s.panes.computers).add_here;
    driver.due = false;
    let number = driver.next_number();
    driver.reading = Some(number);
    #[cfg(test)]
    if let Some(script) = &mut driver.script {
        script.status_reads += 1;
        if let Some((exit, stdout)) = script.statuses.pop_front() {
            let mut here = said::status(exit, stdout.as_bytes());
            if let Some(Standing::In(account)) = &here
                && app_account.as_ref() == Some(account)
                && let Some(reply) = script.memberships.pop_front()
            {
                here = said::connected(account.clone(), reply);
            }
            let _ = driver.send.send(Arrived::Status(number, here));
        }
        return;
    }
    let Some((runtime, waker, conn)) = link else {
        return;
    };
    let out = Out(driver.send.clone(), waker);
    runtime.spawn(async move {
        let answer = tokio::time::timeout(STATUS_WAIT, ck::answer(said::status_args(), true)).await;
        let (exit, standing) = match answer {
            Ok(Ok((exit, stdout))) => (exit, said::status(exit, &stdout)),
            _ => (None, None),
        };
        // A terminal login can install just the machine key. Only Connected
        // Devices can tell whether this computer joined through that login.
        let standing = match standing {
            Some(Standing::In(account)) if app_account.as_ref() == Some(&account) => match conn {
                Some(conn) => {
                    use alfonso_core::wire::{Op, call_options};
                    let reply = conn
                        .call(
                            Op::CallosumAccountRead,
                            &serde_json::json!({}),
                            call_options(),
                        )
                        .await;
                    said::connected(account, reply)
                }
                None => None,
            },
            other => other,
        };
        alfonso_core::log_line!(
            "account status: {} (exit {exit:?})",
            match &standing {
                None => "not known",
                Some(Standing::NotIn) => "this computer is in no account",
                Some(Standing::Joining(_)) => "this computer asked to join an account",
                Some(Standing::In(_)) => "this computer is in an account",
                Some(Standing::Removed(_)) => "this computer's key was revoked",
                Some(Standing::NeedsPairing(_)) => "Connected Devices is not enrolled",
                Some(Standing::DifferentAccounts) => "Connected Devices is in another account",
                Some(Standing::AccountDeleted) => "this computer's account was deleted",
            }
        );
        out.send(Arrived::Status(number, standing));
    });
}

fn expire_busy(s: &mut App, tx: &mut Tx) -> bool {
    let driver = &s.panes.computers.add_here;
    let Some(until) = driver.busy_until.filter(|_| driver.seen.shown) else {
        return false;
    };
    let now = shared_clock::now(s, tx);
    if now.seconds() < until {
        tx.wake_at(now.wake(until));
        return false;
    }
    s.panes.computers.add_here.busy_until = None;
    true
}

/// Right after this computer was added, asks for the computers again every
/// half second until Connected Devices has its list, or half a minute has
/// passed.
fn settle(s: &mut App, tx: &mut Tx) -> bool {
    let Some(settling) = &s.panes.computers.add_here.settling else {
        return false;
    };
    let now = shared_clock::now(s, tx).seconds();
    let listed = matches!(&s.data.computers.read, Some(Ok(list)) if list.registry == "synced");
    if listed || now >= settling.until {
        s.panes.computers.add_here.settling = None;
        return true;
    }
    if !s.panes.computers.add_here.seen.shown {
        return false;
    }
    if settling
        .asked
        .is_none_or(|asked| now - asked >= SETTLE_EVERY)
    {
        if let Some(settling) = &mut Shown::quiet(&mut s.panes.computers).add_here.settling {
            settling.asked = Some(now);
        }
        Shown::quiet(&mut s.data.computers).ask_now();
    }
    tx.wake_after(Duration::from_secs_f64(SETTLE_EVERY));
    false
}

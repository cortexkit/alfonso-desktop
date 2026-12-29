//! Open Alfonso again, from the press to Subconscious's answer: two of the
//! app's windows on one connection whose every check says the installed copy
//! can open, the app's own quit, and its last step.

use super::*;
use crate::drafts::DraftsFile;
use crate::module_health::recovery::PRIMARY;
use crate::placement::WindowFile;
use crate::placement::last_step::LastStep;
use crate::screen_tests::rect_of;
use crate::state::App;
use alfonso_core::gate::{Gate, Operation};
use alfonso_core::instance::{Claim, claim};
use alfonso_core::placement::{FILE_NAME, WindowRecord};
use alfonso_core::wire::recognition::{Limits, NotOpened};
use rune::accesskit::Action;
use rune::{Env, Key, KeyEvent, Mods, QuitReason, QuitResponse, Shell};
use subc_client_rs::{AppOpenError, AppOpenReply, AppOpenStatus};

mod restarted;
mod start;
mod telling;

const SECOND: &str = "window-2";
const LOCK: &str = "running.lock";
/// Long enough that no answer here is cut short by it.
const PATIENT: Limits = Limits {
    connection: LIMIT,
    answer: LIMIT,
};

type Opened = Option<Result<AppOpenReply, NotOpened>>;

fn ready() -> Script {
    Script::new(neither(), launch("ready_release"))
}

/// The app on its page after the first check. The test ends the pause before
/// each next one.
struct Desk {
    rt: rune::Runtime<App>,
    timers: Receiver<(Duration, RetryTask)>,
    timer: Option<RetryTask>,
    dials: Arc<AtomicUsize>,
    last: LastStep,
    /// Where the pointer last went down.
    pointer: (f32, f32),
}

impl Desk {
    fn new(file: PathBuf, config: Option<&Path>) -> Self {
        let mut desk = Self::connecting(file, config);
        desk.checked(1);
        desk
    }

    /// The app with its first check still out.
    fn connecting(file: PathBuf, config: Option<&Path>) -> Self {
        let _ = crate::state::OPTIONS.set(crate::state::Options {
            sample: true,
            ..Default::default()
        });
        let record = |page: &str| WindowRecord {
            page: page.into(),
            ..WindowRecord::default()
        };
        let windows = WindowFile::chosen(config, vec![record("Focus"), record("Fleet")]);
        let mut rt = crate::placement::start(crate::app(), windows, &[], false)
            .headless_runtime((1200., 800.), Env::new(false, 1.));
        rt.frame(0.);
        assert_eq!(rt.shared_window_keys(), [SECOND]);

        let (live, timers, dials) = live(file, ELSEWHERE, DEFAULT_CALL_TIMEOUT);
        rt.update(|s, _| {
            s.model.source = alfonso_core::model::Source::Live;
            *s.data.link = Link::Connecting;
            *s.live = Some(live);
            let now = crate::gate::now(s);
            for window in s.windows.iter_mut() {
                *window.gate = Gate::settled(now);
            }
        });
        let _ = crate::gate::take_authorized();
        let last = rt.state.window_place.last_step.clone();
        Self {
            rt,
            timers,
            timer: None,
            dials,
            last,
            pointer: (0., 0.),
        }
    }

    /// Waits until the check numbered `check` is answered.
    #[track_caller]
    fn answered(&mut self, check: u64) {
        let (_, timer) = self.timers.recv_timeout(LIMIT).expect("a check should end");
        self.timer = Some(timer);
        frames_until(&mut self.rt, "the page", |s| {
            *s.data.link_try == Some(check) && *s.data.link == Link::Recovery(Recovery::Installed)
        });
    }

    /// [`Self::answered`], and both windows show the page.
    #[track_caller]
    fn checked(&mut self, check: u64) {
        self.answered(check);
        for window in [None, Some(SECOND)] {
            self.on(window, |rt| {
                rt.frame(0.);
                rt.frame(0.);
                assert!(rect_of(rt, PRIMARY).is_some());
            });
        }
    }

    fn on<R>(&mut self, window: Option<&str>, act: impl FnOnce(&mut rune::Runtime<App>) -> R) -> R {
        match window {
            None => act(&mut self.rt),
            Some(key) => self.rt.with_window(key, act).expect("the window is open"),
        }
    }

    // The presses below take no time on a window's clock, so that none of
    // their frames comes after the one a quit was asked for in.
    fn down(&mut self, window: Option<&str>) {
        self.pointer = self.on(window, |rt| {
            let [x, y, w, h] = rect_of(rt, PRIMARY).expect("the button is drawn");
            let (x, y) = (x + w / 2., y + h / 2.);
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.frame(0.);
            (x, y)
        });
    }

    fn up(&mut self, window: Option<&str>) {
        let (x, y) = self.pointer;
        self.on(window, |rt| {
            rt.pointer_up(x, y);
            rt.frame(0.);
        });
    }

    fn press(&mut self, window: Option<&str>) {
        self.down(window);
        self.up(window);
    }

    fn enter(&mut self, window: Option<&str>) {
        self.on(window, |rt| {
            rt.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            });
            rt.frame(0.);
        });
    }

    /// The press that was let through quits the app, once `ck` was asked for a
    /// version that waits. Here it gives no answer.
    #[track_caller]
    fn reopens(&mut self, name: &str) {
        let until = Instant::now() + LIMIT;
        while !self.quits() {
            assert!(Instant::now() < until, "{name}: the app stays open");
            self.rt.frame(0.);
            // A test may have closed it.
            let _ = self.rt.with_window(SECOND, |rt| rt.frame(0.));
        }
    }

    /// Ends the pause before the next check.
    fn time_is_up(&mut self) {
        self.timer.take().expect("a pause is running")();
    }

    fn quits(&self) -> bool {
        self.rt.shell_request == Some(Shell::Quit)
    }

    /// The app quits, whoever asked for it, and takes its last step.
    fn quit(&mut self, file: PathBuf) -> Opened {
        self.quit_within(file, PATIENT)
    }

    fn quit_within(&mut self, file: PathBuf, limits: Limits) -> Opened {
        assert_eq!(
            self.rt.request_quit(QuitReason::User),
            QuitResponse::Quit,
            "the quit was refused"
        );
        self.last
            .end(move || dial(file, DEFAULT_CALL_TIMEOUT), limits)
    }

    /// Nothing came of the press: the app isn't quitting, the checks go on,
    /// and a quit for any other reason opens nothing.
    #[track_caller]
    fn nothing_came_of_it(mut self, daemon: &Daemon, name: &str) {
        assert!(!self.quits(), "{name}: the app quits");
        let last = self.rt.state.data.link_try.expect("a check has ended");
        if self.rt.state.data.link.is_connected() {
            assert!(self.quit(daemon.file()).is_none(), "{name}");
        } else {
            let dials = self.dials.load(Ordering::SeqCst);
            self.time_is_up();
            self.checked(last + 1);
            assert_eq!(self.dials.load(Ordering::SeqCst), dials + 1, "{name}");
            assert!(self.quit(daemon.file()).is_none(), "{name}");
        }
        assert!(daemon.held().requests(OPEN).is_empty(), "{name}");
    }

    /// Makes every window one a press counts in at once, so that a refusal
    /// comes from what a test checks and not from the gate's half second.
    fn settle_gates(&mut self) {
        self.rt.update(|s, _| {
            let now = crate::gate::now(s);
            for window in s.windows.iter_mut() {
                *window.gate = Gate::settled(now);
            }
        });
    }
}

/// The lock, kept as `main` keeps it, and whether a second copy could have
/// taken it each time a request to open one came in.
fn locked(daemon: &Daemon, desk: &Desk) -> Arc<Mutex<Vec<bool>>> {
    let folder = daemon.folder.join("lock");
    let Claim::Held(lock) = claim(&folder, LOCK) else {
        panic!("the lock is free");
    };
    desk.last.keep(Some(lock), None);
    let free = Arc::new(Mutex::new(Vec::new()));
    let seen = free.clone();
    daemon.held().script.on_open = Some(Arc::new(move || {
        let claimed = matches!(claim(&folder, LOCK), Claim::Held(_));
        seen.lock().unwrap().push(claimed);
    }));
    free
}

fn launched(opened: &Opened) -> bool {
    matches!(opened, Some(Ok(reply)) if reply.status == AppOpenStatus::Launched)
}

fn only_request(daemon: &Daemon) {
    let held = daemon.held();
    let expected = json!({"op": OPEN, "app": "alfonso-desktop"});
    assert_eq!(held.requests(OPEN), [&expected]);
}

/// Wherever the press was made, and whatever comes between it and the end,
/// one request goes out, and only once a second copy could take the lock.
#[test]
fn one_press_asks_once_for_the_installed_copy_after_the_lock_is_free() {
    for (name, window) in [("the first window", None), ("the second", Some(SECOND))] {
        let daemon = Daemon::start(ready());
        let mut desk = Desk::new(daemon.file(), None);
        let free = locked(&daemon, &desk);
        desk.press(window);
        desk.reopens(name);
        assert_eq!(
            crate::gate::take_authorized(),
            [Operation::open_installed()],
            "{name}"
        );
        assert!(
            matches!(claim(&daemon.folder.join("lock"), LOCK), Claim::Taken),
            "{name}: the lock went before the quit"
        );
        assert!(launched(&desk.quit(daemon.file())), "{name}");
        only_request(&daemon);
        assert_eq!(*free.lock().unwrap(), [true], "{name}");
        // What was asked once isn't asked again.
        let again = desk
            .last
            .end(|| dial(daemon.file(), DEFAULT_CALL_TIMEOUT), PATIENT);
        assert!(again.is_none(), "{name}");
        only_request(&daemon);
    }
}

#[test]
fn a_run_that_never_got_the_lock_opens_the_installed_copy_as_well() {
    let daemon = Daemon::start(ready());
    let mut desk = Desk::new(daemon.file(), None);
    desk.enter(None);
    desk.reopens("a key");
    assert!(launched(&desk.quit(daemon.file())));
    only_request(&daemon);
}

/// Neither the next check's timer, before the quit or after it, nor a move, a
/// change of the active window or a window's close takes back a press that was
/// let through, and no window has a button for another.
#[test]
fn nothing_takes_back_a_press_that_was_let_through() {
    let daemon = Daemon::start(ready());
    let mut desk = Desk::new(daemon.file(), None);
    let free = locked(&daemon, &desk);
    let timer = desk.timer.take().unwrap();
    desk.press(None);
    timer();
    desk.rt.update(|s, _| {
        assert!(!s.live.as_ref().unwrap().connect_now());
        crate::gate::placed(s, crate::state::FIRST, [1., 2., 3., 4.]);
        crate::gate::placed(s, crate::state::FIRST, [5., 6., 7., 8.]);
    });
    desk.rt.window_focus(false);
    desk.rt.frame(0.);
    desk.rt.window_focus(true);
    for window in [None, Some(SECOND)] {
        desk.on(window, |rt| {
            rt.frame(0.);
            assert!(rect_of(rt, PRIMARY).is_none());
        });
    }
    desk.reopens("whatever comes between");
    assert!(desk.rt.request_close_window(SECOND));
    assert!(launched(&desk.quit(daemon.file())));
    only_request(&daemon);
    assert_eq!(*free.lock().unwrap(), [true]);
    assert_eq!(desk.dials.load(Ordering::SeqCst), 1, "a check started");

    // The same with the timer due only once the app has begun to quit.
    let daemon = Daemon::start(ready());
    let mut desk = Desk::new(daemon.file(), None);
    desk.press(None);
    desk.reopens("a late timer");
    desk.rt.request_quit(QuitReason::User);
    desk.time_is_up();
    let opened = desk
        .last
        .end(|| dial(daemon.file(), DEFAULT_CALL_TIMEOUT), PATIENT);
    assert!(launched(&opened));
    only_request(&daemon);
    assert_eq!(desk.dials.load(Ordering::SeqCst), 1, "a check started");
}

/// Between the pointer's going down on the button and coming up, what the
/// person meant can change. Then the press does nothing.
#[test]
fn a_press_held_across_a_change_opens_nothing() {
    type Change = fn(&mut Desk, &Daemon);
    let changes: [(&str, Change); 7] = [
        ("a new check gave the same answer", |desk, _| {
            desk.time_is_up();
            desk.checked(2);
        }),
        (
            "a new check ended and the window hasn't heard of it",
            |desk, _| {
                desk.time_is_up();
                let (_, timer) = desk.timers.recv_timeout(LIMIT).unwrap();
                desk.timer = Some(timer);
            },
        ),
        ("a new check opened the workspace", |desk, daemon| {
            daemon.held().script.describe = recognised();
            desk.time_is_up();
            frames_until(&mut desk.rt, "the link", |s| s.data.link.is_connected());
        }),
        ("the window moved", |desk, _| {
            let first = crate::state::FIRST;
            desk.rt.update(|s, _| {
                let at = s.windows.get(first).placed.unwrap_or_default();
                crate::gate::placed(s, first, [at[0] + 40., at[1], at[2], at[3]]);
                crate::gate::placed(s, first, at);
            });
        }),
        (
            "the window went to the background and came back",
            |desk, _| {
                desk.rt.window_focus(false);
                desk.rt.frame(0.);
                desk.rt.window_focus(true);
                desk.rt.frame(0.);
                desk.settle_gates();
            },
        ),
        ("a script took the window over", |desk, _| {
            desk.rt
                .update(|s, _| s.windows.first_mut().gate.look_only());
        }),
        ("the button was pressed in the other window", |desk, _| {
            desk.enter(Some(SECOND));
        }),
    ];
    for (name, change) in changes {
        let daemon = Daemon::start(ready());
        let mut desk = Desk::new(daemon.file(), None);
        desk.down(None);
        change(&mut desk, &daemon);
        desk.up(None);
        desk.nothing_came_of_it(&daemon, name);
    }
}

/// Two pointers, one in each window. Neither press can be told to be the one
/// that was meant, whichever comes up first.
#[test]
fn presses_in_two_windows_cancel_each_other() {
    for order in [[None, Some(SECOND)], [Some(SECOND), None]] {
        let daemon = Daemon::start(ready());
        let mut desk = Desk::new(daemon.file(), None);
        desk.down(None);
        desk.down(Some(SECOND));
        for window in order {
            desk.up(window);
        }
        desk.nothing_came_of_it(&daemon, "two presses");
    }

    // A press that ended without acting, or whose window closed, is over. It
    // takes nothing from the next one.
    let daemon = Daemon::start(ready());
    let mut desk = Desk::new(daemon.file(), None);
    desk.down(Some(SECOND));
    desk.on(Some(SECOND), |rt| {
        rt.pointer_move(5., 700.);
        rt.pointer_up(5., 700.);
        rt.frame(0.);
    });
    desk.down(Some(SECOND));
    assert!(desk.rt.request_close_window(SECOND));
    assert!(!desk.quits());
    desk.press(None);
    desk.reopens("the press");
    assert!(launched(&desk.quit(daemon.file())));
    only_request(&daemon);
}

/// The frame that runs a press first takes what has arrived, and can draw the
/// button anew for it before the press runs. A key and a screen reader act at
/// once, on a check the person hadn't seen; a pointer only goes down on it.
#[test]
fn a_press_made_as_a_new_answer_comes_in_opens_nothing() {
    let by_key: fn(&mut Desk) = |desk| desk.enter(None);
    let by_reader: fn(&mut Desk) = |desk| {
        assert!(desk.rt.accessibility_action(PRIMARY, Action::Click, None));
        desk.rt.frame(0.);
    };
    let by_pointer: fn(&mut Desk) = |desk| {
        desk.down(None);
        desk.rt.frame(0.);
        desk.up(None);
    };
    for act in [by_key, by_reader, by_pointer] {
        let daemon = Daemon::start(ready());
        let mut desk = Desk::new(daemon.file(), None);
        desk.time_is_up();
        let (_, timer) = desk.timers.recv_timeout(LIMIT).unwrap();
        desk.timer = Some(timer);
        act(&mut desk);
        assert_eq!(*desk.rt.state.data.link_try, Some(2));
        desk.nothing_came_of_it(&daemon, "an older check's button");

        let daemon = Daemon::start(ready());
        let mut desk = Desk::new(daemon.file(), None);
        act(&mut desk);
        desk.reopens("the press");
        assert!(launched(&desk.quit(daemon.file())));
        only_request(&daemon);
    }
}

/// The gate refuses a press in a window that has only just become active. The
/// checks go on as before, one that came due meanwhile among them, and the
/// next press counts.
#[test]
fn a_press_the_gate_refuses_leaves_the_checks_as_they_were() {
    let daemon = Daemon::start(ready());
    let mut desk = Desk::new(daemon.file(), None);
    desk.rt
        .update(|s, _| *s.windows.first_mut().gate = Gate::default());
    desk.press(None);
    assert!(crate::gate::take_attempted().contains(&Operation::open_installed()));
    assert!(crate::gate::take_authorized().is_empty());
    assert!(!desk.quits());
    desk.time_is_up();
    desk.checked(2);
    desk.settle_gates();
    // A click soon after another at the same place is its second half.
    desk.rt.frame(1.);
    desk.press(None);
    desk.reopens("the press");
    assert!(launched(&desk.quit(daemon.file())));
    only_request(&daemon);
}

/// A quit that is taken back is noticed at the next frame, in whichever
/// window that is. A check that came due meanwhile then starts, once, and the
/// person's next quit opens nothing.
#[test]
fn a_quit_that_did_not_happen_is_forgotten() {
    for pressed_in in [None, Some(SECOND)] {
        let daemon = Daemon::start(ready());
        let mut desk = Desk::new(daemon.file(), None);
        desk.press(pressed_in);
        desk.reopens("the press");
        desk.time_is_up();
        assert_eq!(desk.dials.load(Ordering::SeqCst), 1, "held off");
        desk.rt.shell_request = None;
        // Only the first window draws, as when it alone is in sight.
        for _ in 0..3 {
            desk.rt.frame(1. / 60.);
        }
        desk.checked(2);
        assert_eq!(desk.dials.load(Ordering::SeqCst), 2);
        assert!(desk.quit(daemon.file()).is_none());
        assert!(daemon.held().requests(OPEN).is_empty());
    }
}

/// Whatever comes of the request, it is the only one.
#[test]
fn a_refusal_a_lost_answer_and_no_connection_are_final() {
    let pressed = |script| {
        let daemon = Daemon::start(script);
        let mut desk = Desk::new(daemon.file(), None);
        desk.press(None);
        desk.reopens("the press");
        (daemon, desk)
    };

    let mut script = ready();
    script.open = Reply::Refuse("app_not_installed");
    let (daemon, mut desk) = pressed(script);
    let opened = desk.quit(daemon.file());
    assert!(
        matches!(
            &opened,
            Some(Err(NotOpened::Failed(AppOpenError::Refused { code, .. })))
                if code == "app_not_installed"
        ),
        "{opened:?}"
    );
    only_request(&daemon);

    let mut script = ready();
    script.cut = Some(Cut::At(OPEN));
    let (daemon, mut desk) = pressed(script);
    let opened = desk.quit(daemon.file());
    assert!(
        matches!(
            opened,
            Some(Err(NotOpened::Failed(AppOpenError::Call(
                CallError::OutcomeUnknown(_)
            ))))
        ),
        "{opened:?}"
    );
    daemon.wait_for_closed();
    only_request(&daemon);

    let mut script = ready();
    script.open = Reply::Never;
    let (daemon, mut desk) = pressed(script);
    let started = Instant::now();
    let limits = Limits {
        answer: SHORT,
        ..PATIENT
    };
    let opened = desk.quit_within(daemon.file(), limits);
    assert!(
        matches!(opened, Some(Err(NotOpened::NoAnswerInTime))),
        "{opened:?}"
    );
    assert!(started.elapsed() >= SHORT && started.elapsed() < LIMIT);
    only_request(&daemon);

    let (daemon, mut desk) = pressed(ready());
    let connections = daemon.held().connections.len();
    let opened = desk.quit(daemon.folder.join("nothing.json"));
    assert!(
        matches!(opened, Some(Err(NotOpened::NoConnection(_)))),
        "{opened:?}"
    );
    assert_eq!(daemon.held().connections.len(), connections);
    assert!(daemon.held().requests(OPEN).is_empty());
}

#[test]
fn the_last_step_waits_five_seconds_for_a_connection_and_five_minutes_for_confirmation() {
    assert_eq!(
        Limits::AFTER_THE_QUIT,
        Limits {
            connection: Duration::from_secs(5),
            answer: Duration::from_secs(300),
        }
    );
}

#[test]
fn a_run_that_only_looks_never_opens_the_installed_copy() {
    let daemon = Daemon::start(ready());
    let mut desk = Desk::new(daemon.file(), None);
    desk.rt.update(|s, _| {
        for window in s.windows.iter_mut() {
            window.gate.look_only();
        }
    });
    desk.press(None);
    desk.enter(None);
    desk.press(Some(SECOND));
    desk.nothing_came_of_it(&daemon, "a run that only looks");
}

/// Names the folder a child process works in.
const CHILD: &str = "ALFONSO_TEST_REOPEN";
const LINES: usize = 200;

/// The copy that quits, for the test below: it holds the lock, writes its log
/// through the queue and has an unsaved draft and a window on another page.
#[test]
#[ignore = "run only by another test, as a child process"]
fn a_copy_that_quits() {
    let folder = PathBuf::from(std::env::var_os(CHILD).expect("the folder to work in"));
    let config = folder.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let mut desk = Desk::new(folder.join("connection.json"), Some(&config));
    let Claim::Held(lock) = claim(&folder.join("lock"), LOCK) else {
        panic!("the lock is free");
    };
    log::to_file(&folder.join("app.log")).unwrap();
    desk.last
        .keep(Some(lock), Some(log::background().expect("the writer")));
    desk.rt.update(|s, _| {
        *s.drafts = DraftsFile::open(Some(&config));
        s.drafts.set_text("chat", "An unsent thought".into());
        s.windows.first_mut().pages.shown = "Fleet".into();
    });
    std::fs::write(folder.join("ready"), "").unwrap();
    let until = Instant::now() + LIMIT;
    while !folder.join("go").exists() {
        assert!(Instant::now() < until, "the other process never answered");
        std::thread::sleep(Duration::from_millis(1));
    }
    desk.press(None);
    desk.reopens("the press");
    desk.rt.request_quit(QuitReason::User);
    for line in 1..=LINES {
        alfonso_core::log_line!("queued line {line}");
    }
    let opened = desk
        .last
        .end(|| dial(folder.join("connection.json"), LIMIT), PATIENT);
    assert!(launched(&opened), "{opened:?}");
}

/// Two processes, as the two copies are. The other one can't take the lock
/// while the app runs, and can when Subconscious gets the request. By then
/// everything the quit saves, and every line of the log, is on the disk.
#[test]
fn another_process_can_take_over_when_the_request_arrives() {
    let daemon = Daemon::start(ready());
    let arrived = Arc::new(Mutex::new(None));
    let (folder, seen) = (daemon.folder.clone(), arrived.clone());
    daemon.held().script.on_open = Some(Arc::new(move || {
        let read = |file: PathBuf| std::fs::read_to_string(file).unwrap_or_default();
        *seen.lock().unwrap() = Some((
            matches!(claim(&folder.join("lock"), LOCK), Claim::Held(_)),
            read(folder.join("config").join(FILE_NAME)),
            read(folder.join("config").join(alfonso_core::drafts::FILE)),
            read(folder.join("app.log")),
        ));
    }));
    let said = std::fs::File::create(daemon.folder.join("child.txt")).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "source::connection::check_tests::reopen::a_copy_that_quits",
            "--ignored",
            "--nocapture",
        ])
        .env(CHILD, &daemon.folder)
        .stdout(said.try_clone().unwrap())
        .stderr(said)
        .spawn()
        .unwrap();
    let words = || std::fs::read_to_string(daemon.folder.join("child.txt")).unwrap_or_default();
    let until = Instant::now() + 3 * LIMIT;
    while !daemon.folder.join("ready").exists() {
        assert!(
            child.try_wait().unwrap().is_none() && Instant::now() < until,
            "the other copy never got ready: {}",
            words()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let before = claim(&daemon.folder.join("lock"), LOCK);
    std::fs::write(daemon.folder.join("go"), "").unwrap();
    assert!(child.wait().unwrap().success(), "{}", words());
    assert!(matches!(before, Claim::Taken), "{before:?}");

    only_request(&daemon);
    let arrived = arrived.lock().unwrap().take();
    let (free, windows, drafts, log) = arrived.expect("the request came");
    assert!(free, "the lock was still held");
    assert!(windows.contains("\"Fleet\""), "{windows}");
    assert!(!windows.contains("\"Focus\""), "{windows}");
    assert!(drafts.contains("An unsent thought"), "{drafts}");
    for line in 1..=LINES {
        assert!(log.contains(&format!("queued line {line}\n")), "{line}");
    }
}

//! One press on Start CortexKit, from a computer where the service isn't
//! running to the installed copy opening in place of one Subconscious doesn't
//! recognise. The app has two windows throughout, and the starts are played
//! back, so nothing here runs `ck`.

use alfonso_core::panes::doctor::CalledFrom;
use alfonso_core::stack::{Here, Start, Started, start_operation};

use super::*;
use crate::module_health::recovery::DOCTOR;
use crate::module_health::{CANCEL_START, START_BUTTON};
use crate::screen_tests::click;
use crate::source::stack::Read;

/// Where the connection file is while the service doesn't run.
fn away(daemon: &Daemon) -> PathBuf {
    daemon.folder.join("away.json")
}

/// The service is up: a check finds it from now on.
fn comes_up(daemon: &Daemon) {
    std::fs::rename(away(daemon), daemon.file()).unwrap();
}

/// The app on a computer whose service was stopped, once its first try has
/// found nothing to connect to.
fn stopped(script: Script) -> (Daemon, Desk) {
    let daemon = Daemon::start(script);
    std::fs::rename(daemon.file(), away(&daemon)).unwrap();
    let mut desk = Desk::connecting(daemon.file(), None);
    desk.failed(1);
    desk.offer_start();
    (daemon, desk)
}

impl Desk {
    /// Waits until the window shows that the try numbered `number` got no
    /// answer about this copy.
    #[track_caller]
    fn failed(&mut self, number: u64) {
        let (_, timer) = self.timers.recv_timeout(LIMIT).expect("the try should end");
        self.timer = Some(timer);
        frames_until(&mut self.rt, "the failed try", |s| {
            *s.data.link_try == Some(number) && matches!(*s.data.link, Link::Unavailable(_))
        });
    }

    /// `ck` said that the service doesn't run, so each window offers to start
    /// it.
    fn offer_start(&mut self) {
        self.rt.update(|s, _| {
            s.service.plays_starts = true;
            *s.data.stack = Read {
                here: Here::NotRunning,
                start: Start::None,
            };
        });
        self.draw();
    }

    /// Draws both windows, with no time passing.
    fn draw(&mut self) {
        for window in [None, Some(SECOND)] {
            self.on(window, |rt| {
                rt.frame(0.);
                rt.frame(0.);
            });
        }
    }

    #[track_caller]
    fn click(&mut self, window: Option<&str>, key: &str) {
        self.on(window, |rt| {
            let at = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"));
            click(rt, at);
        });
        self.draw();
    }

    /// Presses Start CortexKit, or its Try again, and the input gate lets the
    /// press through as the one operation that covers both steps.
    #[track_caller]
    fn start(&mut self, window: Option<&str>) {
        let _ = crate::gate::take_authorized();
        self.click(window, START_BUTTON);
        assert_eq!(crate::gate::take_authorized(), [start_operation()]);
        assert_eq!(self.rt.state.data.stack.start, Start::Waiting);
    }

    /// `ck` reports how the start ended.
    fn reports(&mut self, started: Started) {
        self.rt
            .update(|s, _| s.service.finish_start(&mut s.data, started));
        self.draw();
    }

    /// The page stands, the app isn't quitting, and a press on the page's own
    /// button opens the installed copy, once.
    #[track_caller]
    fn the_page_needs_its_own_press(mut self, daemon: &Daemon, name: &str) {
        self.draw();
        assert!(!self.quits(), "{name}: the app quits");
        assert!(daemon.held().requests(OPEN).is_empty(), "{name}");
        self.press(None);
        assert!(self.quits(), "{name}: the button does nothing");
        assert_eq!(
            crate::gate::take_authorized(),
            [Operation::open_installed()],
            "{name}"
        );
        assert!(launched(&self.quit(daemon.file())), "{name}");
        only_request(daemon);
    }
}

#[test]
fn one_press_of_start_cortexkit_also_opens_the_installed_copy_once() {
    for (name, window) in [("the first window", None), ("the second", Some(SECOND))] {
        let (daemon, mut desk) = stopped(ready());
        let free = locked(&daemon, &desk);
        desk.start(window);
        assert!(!desk.quits(), "{name}: the app quit before an answer");
        comes_up(&daemon);
        desk.reports(Started::Yes);
        // Both windows draw the page for a frame, where no button takes a
        // press any more.
        desk.checked(2);
        assert!(desk.quits(), "{name}: the page needs another press");
        for window in [None, Some(SECOND)] {
            desk.click(window, DOCTOR);
            desk.press(window);
        }
        assert!(
            desk.rt.state.windows.iter().all(|at| at.dialog.is_none()),
            "{name}: the page took a press"
        );
        assert!(crate::gate::take_authorized().is_empty(), "{name}");
        assert!(launched(&desk.quit(daemon.file())), "{name}");
        only_request(&daemon);
        assert_eq!(*free.lock().unwrap(), [true], "{name}");
        assert_eq!(desk.dials.load(Ordering::SeqCst), 2, "{name}");
        let again = desk
            .last
            .end(|| dial(daemon.file(), DEFAULT_CALL_TIMEOUT), PATIENT);
        assert!(again.is_none(), "{name}");
        only_request(&daemon);
    }
}

#[test]
fn try_again_after_a_failed_start_covers_the_installed_copy_as_well() {
    for ended in [Started::Failed, Started::Refused] {
        let (daemon, mut desk) = stopped(ready());
        desk.start(None);
        desk.reports(ended);
        // A click soon after another on the same control is its second half.
        desk.rt.frame(1.);
        desk.start(None);
        comes_up(&daemon);
        desk.reports(Started::Yes);
        desk.checked(2);
        assert!(desk.quits(), "{ended:?}");
        assert!(launched(&desk.quit(daemon.file())), "{ended:?}");
        only_request(&daemon);
    }
}

/// The service can still be coming up when a connection to it drops.
#[test]
fn a_connection_lost_before_the_answer_leaves_the_press_as_it_was() {
    let mut script = ready();
    script.cut = Some(Cut::At(LAUNCH));
    let (daemon, mut desk) = stopped(script);
    desk.start(None);
    comes_up(&daemon);
    desk.reports(Started::Yes);
    desk.failed(2);
    assert_eq!(*desk.rt.state.data.link, ended());
    desk.draw();
    assert!(!desk.quits());
    desk.time_is_up();
    desk.checked(3);
    assert!(desk.quits());
    assert!(launched(&desk.quit(daemon.file())));
    only_request(&daemon);
}

/// What comes between the press and the answer that the installed copy can
/// open. The service comes up in each case, whatever `ck` said.
#[test]
fn whatever_ends_what_the_press_covers_leaves_the_page_to_its_own_press() {
    type End = fn(&mut Desk);
    let ends: [(&str, End); 7] = [
        ("the start was refused", |desk| {
            desk.reports(Started::Refused);
        }),
        ("the start failed", |desk| desk.reports(Started::Failed)),
        ("Cancel, and the start went on", |desk| {
            desk.click(None, CANCEL_START);
            assert_eq!(desk.rt.state.data.stack.start, Start::None);
            desk.reports(Started::Yes);
        }),
        // The two answers Subconscious's stand-in can't give here, before the
        // one it does.
        ("the workspace opened", |desk| {
            desk.rt.update(|s, _| *s.data.link = CONNECTED);
            desk.draw();
        }),
        ("another page of this kind came", |desk| {
            let page = Recovery::Unchecked { cdhash: None };
            desk.rt.update(|s, _| *s.data.link = Link::Recovery(page));
            desk.draw();
        }),
        ("two minutes passed", |desk| {
            desk.rt.frame(120.);
        }),
        // What Rune calls as the app starts to quit. The windows stay open
        // here, so an answer can still come in.
        ("the app began to quit", |desk| {
            desk.rt.update(crate::placement::quit);
        }),
    ];
    for (name, end) in ends {
        let (daemon, mut desk) = stopped(ready());
        desk.start(None);
        end(&mut desk);
        comes_up(&daemon);
        desk.time_is_up();
        desk.checked(2);
        desk.the_page_needs_its_own_press(&daemon, name);
    }

    // A little less than two minutes is still in time.
    let (daemon, mut desk) = stopped(ready());
    desk.start(None);
    desk.rt.frame(119.);
    comes_up(&daemon);
    desk.time_is_up();
    desk.checked(2);
    assert!(desk.quits());
}

/// The doctor can be opened from the command list while CortexKit starts, and
/// the person may be reading it when the answer comes.
#[test]
fn an_open_dialog_is_never_closed_by_the_press() {
    let (daemon, mut desk) = stopped(ready());
    desk.start(None);
    desk.rt.update(|s, tx| {
        s.open_doctor(tx.window_key(), CalledFrom::CommandList, None, None);
    });
    comes_up(&daemon);
    desk.time_is_up();
    desk.checked(2);
    desk.draw();
    assert!(!desk.quits());
    assert!(desk.rt.state.windows.iter().any(|at| at.dialog.is_some()));
    desk.rt.update(crate::dialog::close);
    desk.the_page_needs_its_own_press(&daemon, "the doctor was open");
}

/// The press is used up by the quit it asked for, also when that quit is taken
/// back: the next answer asks for none.
#[test]
fn a_quit_that_did_not_happen_uses_the_press_up() {
    let (daemon, mut desk) = stopped(ready());
    desk.start(None);
    comes_up(&daemon);
    desk.reports(Started::Yes);
    desk.checked(2);
    assert!(desk.quits());
    desk.rt.shell_request = None;
    for _ in 0..3 {
        desk.rt.frame(1. / 60.);
    }
    desk.time_is_up();
    desk.checked(3);
    desk.the_page_needs_its_own_press(&daemon, "a quit taken back");
}

/// The person may have work in the windows of a copy that has shown the
/// workspace. The app follows a connection it has made for as long as it runs,
/// so the test says itself that it was lost and what came after.
#[test]
fn a_copy_that_has_shown_the_workspace_never_closes_itself() {
    let mut script = ready();
    script.describe = recognised();
    let daemon = Daemon::start(script);
    let mut desk = Desk::connecting(daemon.file(), None);
    frames_until(&mut desk.rt, "the workspace", |s| {
        s.data.link.is_connected()
    });
    desk.rt.update(|s, _| *s.data.link = ended());
    desk.offer_start();
    desk.start(None);
    desk.reports(Started::Yes);
    desk.rt
        .update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
    desk.the_page_needs_its_own_press(&daemon, "the workspace was open before");
}

#[test]
fn a_window_a_script_drives_never_uses_the_press() {
    let (daemon, mut desk) = stopped(ready());
    desk.start(None);
    desk.rt.update(|s, _| {
        for window in s.windows.iter_mut() {
            window.gate.look_only();
        }
    });
    comes_up(&daemon);
    // A window that only looks starts no try of its own; the timer still does.
    desk.time_is_up();
    desk.checked(2);
    desk.nothing_came_of_it(&daemon, "a script took the windows over");
}

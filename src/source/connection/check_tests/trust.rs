//! Trust this build, from the press to the check that follows: two of the
//! app's windows over the app's own client, whose first check says that this
//! is a development build nobody trusted yet. The stand-in service gets the
//! request as the client sends it, and answers when the test says so.

use super::*;
use crate::dialog::Dialog;
use crate::module_health::recovery::tests::{replace_program, runs_from, take_spoken};
use crate::module_health::recovery::{COMMAND, DOCTOR, PRIMARY, RECOVERY};
use crate::screen_tests::rect_of;
use crate::state::{App, FIRST};
use alfonso_core::gate::{Gate, Operation};
use alfonso_core::placement::WindowRecord;
use rune::accesskit::Action;
use rune::{Env, Key, KeyEvent, Mods, Runtime as Window};
use tokio::runtime::Handle;

const SECOND: &str = "window-2";
/// The place and, with [`HASH`], the build that the service's samples name.
const BUNDLE: &str = "/absolute/path/Alfonso.app";
const TRUST_BUILD: &str = "Trust this build";
const WAITING: &str = "Waiting for approval…";
const CHECK_AGAIN: &str = "Check again";

/// A request the service has, by the number of the connection it came over.
struct Asked(usize);

fn service(ops: Value, capabilities: Value) -> Reply {
    Reply::Body(json!({
        "op": SERVICE, "protocol_ver": 1, "subc_ops": ops,
        "capabilities": capabilities, "connected_clients": 1
    }))
}

fn untrusted_script() -> Script {
    let mut script = Script::new(untrusted(), Reply::Never);
    script.service = service(
        sample("hello-ack-subc-ops-macos.json"),
        sample("hello-ack-subc-capabilities-macos.json"),
    );
    script
}

fn entry(name: &str) -> Reply {
    Reply::Body(sample(name))
}

fn refusal_of(name: &str) -> Reply {
    Reply::Error(sample(name))
}

fn frames(rt: &mut Window<App>) {
    rt.frame(0.);
    rt.frame(0.);
}

struct Desk {
    rt: Window<App>,
    timers: Receiver<(Duration, RetryTask)>,
    timer: Option<RetryTask>,
    dials: Arc<AtomicUsize>,
    held: Arc<Mutex<Held>>,
    service: Handle,
    /// How many requests the test has seen.
    seen: usize,
    pointer: (f32, f32),
}

impl Desk {
    /// The app on its page after the first check.
    fn new(daemon: &Daemon) -> Self {
        let mut desk = Self::starting(daemon);
        desk.checked(1);
        desk
    }

    fn starting(daemon: &Daemon) -> Self {
        let _ = crate::state::OPTIONS.set(crate::state::Options {
            sample: true,
            ..Default::default()
        });
        let record = |page: &str| WindowRecord {
            page: page.into(),
            ..WindowRecord::default()
        };
        let windows =
            crate::placement::WindowFile::chosen(None, vec![record("Focus"), record("Fleet")]);
        let mut rt = crate::placement::start(crate::app(), windows, &[], false)
            .headless_runtime((1200., 800.), Env::new(false, 1.));
        rt.frame(0.);
        assert_eq!(rt.shared_window_keys(), [SECOND]);

        let (live, timers, dials) = live(daemon.file(), MAC, DEFAULT_CALL_TIMEOUT);
        rt.update(|s, _| {
            runs_from(s, BUNDLE);
            s.model.source = alfonso_core::model::Source::Live;
            *s.data.link = Link::Connecting;
            *s.live = Some(live);
        });
        let mut desk = Self {
            rt,
            timers,
            timer: None,
            dials,
            held: daemon.held.clone(),
            service: daemon.runtime.handle().clone(),
            seen: 0,
            pointer: (0., 0.),
        };
        desk.settle_gates();
        let _ = crate::gate::take_authorized();
        let _ = take_spoken();
        desk
    }

    /// Waits until the check numbered `check` has ended with the page, and
    /// both windows show it.
    #[track_caller]
    fn checked(&mut self, check: u64) {
        let (_, timer) = self.timers.recv_timeout(LIMIT).expect("a check should end");
        self.timer = Some(timer);
        self.until("the page", |s| {
            *s.data.link_try == Some(check) && matches!(*s.data.link, Link::Recovery(_))
        });
    }

    /// Draws until `ready`, and then what both windows make of it.
    #[track_caller]
    fn until(&mut self, what: &str, ready: impl Fn(&App) -> bool) {
        frames_until(&mut self.rt, what, ready);
        frames(&mut self.rt);
        if self.rt.shared_window_keys() == [SECOND] {
            self.on(Some(SECOND), frames);
        }
    }

    fn on<R>(&mut self, window: Option<&str>, act: impl FnOnce(&mut Window<App>) -> R) -> R {
        match window {
            None => act(&mut self.rt),
            Some(key) => self.rt.with_window(key, act).expect("the window is open"),
        }
    }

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

    /// A click of its own, never the second of a double click.
    fn press(&mut self, window: Option<&str>) {
        self.rt.frame(1.);
        self.on(window, |rt| rt.frame(1.));
        self.down(window);
        self.up(window);
    }

    fn key(&mut self, window: Option<&str>, key: Key) {
        self.on(window, |rt| {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            frames(rt);
        });
    }

    /// Ends the pause before the next check.
    fn time_is_up(&mut self) {
        self.timer.take().expect("a pause is running")();
    }

    fn settle_gates(&mut self) {
        self.rt.update(|s, _| {
            let now = crate::gate::now(s);
            for window in s.windows.iter_mut() {
                *window.gate = Gate::settled(now);
            }
        });
    }

    /// The first button's words in the window `window`, if it has one.
    fn button(&mut self, window: Option<&str>) -> Option<String> {
        self.on(window, |rt| {
            let element = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(PRIMARY))?;
            element.label
        })
    }

    fn says(&mut self, window: Option<&str>, words: &str) -> bool {
        self.on(window, |rt| {
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.text.as_deref() == Some(words))
        })
    }

    /// The one request that went out, which is for the build and the place
    /// the page speaks of and is all that a press authorised.
    #[track_caller]
    fn asked(&mut self) -> Asked {
        let until = Instant::now() + LIMIT;
        while self.requests() == self.seen {
            assert!(Instant::now() < until, "one request");
            std::thread::sleep(Duration::from_millis(1));
        }
        self.seen += 1;
        self.no_more("a second request");
        let asked = {
            let held = self.held.lock().unwrap();
            let expected = sample("app-trust-request-expected-cdhash.json");
            assert_eq!(held.requests(TRUST).last(), Some(&&expected));
            let over = |one: &Connection| one.trust.is_some();
            let connection = held.connections.iter().position(over).unwrap();
            let asked = &held.asked()[connection];
            assert_eq!(asked[..3], TRUST_CHECK, "it reported the build");
            assert!(asked[3..].iter().all(|op| *op == TRUST), "{asked:?}");
            Asked(connection)
        };
        assert_eq!(
            crate::gate::take_authorized(),
            [Operation {
                kind: "app.trust",
                target: BUNDLE.into(),
                choice: HASH.into(),
            }]
        );
        asked
    }

    fn requests(&self) -> usize {
        self.held.lock().unwrap().requests(TRUST).len()
    }

    /// The service has no request but those the test has seen.
    #[track_caller]
    fn no_more(&self, name: &str) {
        assert_eq!(self.requests(), self.seen, "{name}");
    }

    /// The service's answer goes out.
    #[track_caller]
    fn reply(&self, Asked(connection): Asked, reply: Reply) {
        let waiting = self.held.lock().unwrap().connections[connection]
            .trust
            .take();
        let (writer, request) = waiting.expect("the request is still open");
        self.service.spawn(async move {
            answer(&mut *writer.lock().await, &request, reply).await;
        });
    }

    /// Answers the request, and waits until the window has heard of it.
    #[track_caller]
    fn answer(&mut self, asked: Asked, reply: Reply) {
        let changes = self.rt.state.data.trust.changes();
        self.reply(asked, reply);
        self.until("the attempt should end", |s| {
            s.data.trust.changes() > changes
        });
    }

    /// Nothing went out, and the checks go on as if nothing was pressed.
    #[track_caller]
    fn nothing_was_asked(mut self, name: &str) {
        assert!(!self.rt.state.data.trust.is_waiting(), "{name}");
        if !self.rt.state.data.link.is_connected() {
            let last = self.rt.state.data.link_try.expect("a check has ended");
            self.time_is_up();
            self.checked(last + 1);
        }
        self.no_more(name);
        assert!(crate::gate::take_authorized().is_empty(), "{name}");
    }
}

/// Wherever and however the person presses, one request names the build on the
/// page, over the connection that reported it. The approval alone opens
/// nothing: a new connection does, once its own check knows this copy.
#[test]
fn one_press_asks_once_and_only_a_new_connection_opens_the_workspace() {
    type Press = fn(&mut Desk);
    let presses: [(&str, Press); 4] = [
        ("a click", |desk| desk.press(None)),
        ("a click in the second window", |desk| {
            desk.press(Some(SECOND))
        }),
        ("Return", |desk| desk.key(None, Key::Enter)),
        ("a screen reader", |desk| {
            assert!(desk.rt.accessibility_action(PRIMARY, Action::Click, None));
            desk.rt.frame(0.);
        }),
    ];
    for (name, press) in presses {
        let daemon = Daemon::start(untrusted_script());
        let mut desk = Desk::new(&daemon);
        for window in [None, Some(SECOND)] {
            assert_eq!(desk.button(window).as_deref(), Some(TRUST_BUILD), "{name}");
            assert!(desk.on(window, |rt| rect_of(rt, COMMAND)).is_none());
        }
        press(&mut desk);
        let asked = desk.asked();
        desk.until("the wait", |s| s.data.trust.is_waiting());
        for window in [None, Some(SECOND)] {
            assert_eq!(desk.button(window).as_deref(), Some(WAITING), "{name}");
        }
        // The check that comes due meanwhile would close the connection.
        desk.time_is_up();
        frames(&mut desk.rt);
        assert_eq!(desk.dials.load(Ordering::SeqCst), 1, "{name}");
        assert!(!daemon.held().connections[0].over, "{name}");

        // Subconscious still doesn't know this copy, so nothing opens.
        desk.answer(asked, entry("app-trust-added.json"));
        assert!(!desk.rt.state.data.link.is_connected(), "{name}");
        desk.checked(2);
        assert_eq!(desk.button(None).as_deref(), Some(TRUST_BUILD), "{name}");
        assert_eq!(desk.dials.load(Ordering::SeqCst), 2, "{name}");

        // Asked once more, and known from then on.
        press(&mut desk);
        let asked = desk.asked();
        daemon.held().script.describe = recognised();
        desk.answer(asked, entry("app-trust-already-trusted.json"));
        desk.until("the workspace", |s| s.data.link.is_connected());
        assert!(rect_of(&desk.rt, RECOVERY).is_none(), "{name}");
        assert_eq!(desk.dials.load(Ordering::SeqCst), 3, "{name}");
        let held = daemon.held();
        for asked in &held.asked()[..2] {
            assert_eq!(*asked, [&TRUST_CHECK[..], &[TRUST]].concat(), "{name}");
        }
        assert!(held.connections[0].over && held.connections[1].over);
        assert!(!held.connections[2].over);
        drop(held);
        desk.no_more(name);
    }
}

/// The words of the wait, and what still works beside it. A second press,
/// there or in the other window, adds nothing.
#[test]
fn one_attempt_runs_for_all_windows_and_is_spoken_of_once() {
    let daemon = Daemon::start(untrusted_script());
    let mut desk = Desk::new(&daemon);
    assert!(take_spoken().is_empty(), "the offer isn't news");
    desk.press(None);
    let asked = desk.asked();
    desk.until("the wait", |s| s.data.trust.is_waiting());
    let wait = "Complete the approval in the system window. It may be behind this window.";
    for window in [None, Some(SECOND)] {
        assert!(desk.says(window, wait));
        desk.press(window);
        desk.key(window, Key::Enter);
    }
    desk.no_more("a second request");
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(take_spoken(), [wait]);

    // The doctor opens beside the wait, and closes again.
    desk.key(None, Key::Tab);
    desk.key(None, Key::Enter);
    let doctor = |desk: &Desk| {
        matches!(
            &*desk.rt.state.windows.first().dialog,
            Some(Dialog::Doctor(_))
        )
    };
    assert!(doctor(&desk), "{DOCTOR} did nothing");
    desk.key(None, Key::Escape);
    assert!(!doctor(&desk));

    desk.answer(asked, refusal_of("app-trust-timeout.json"));
    let ended = "The approval took too long. Try again.";
    for window in [None, Some(SECOND)] {
        assert!(desk.says(window, ended));
        assert_eq!(desk.button(window).as_deref(), Some(TRUST_BUILD));
    }
    assert_eq!(take_spoken(), [ended], "once for both windows");
    // The keyboard is still on the button, which works at once.
    desk.key(None, Key::Enter);
    let asked = desk.asked();
    // The check that follows gets no answer for now.
    daemon.held().script.describe = Reply::Never;
    desk.answer(asked, entry("app-trust-added.json"));
    for window in [None, Some(SECOND)] {
        assert!(desk.says(window, "This build is trusted"));
        assert!(desk.says(window, "Connecting again…"));
        assert_eq!(desk.button(window), None);
    }
    assert_eq!(
        take_spoken(),
        [wait, "This build is trusted. Connecting again…"]
    );
    // It fails with its connection, and the next one knows this copy.
    daemon.wait_for("the check", |held| held.requests(DESCRIBE).len() == 3);
    daemon.held().script.describe = recognised();
    daemon.end_connections();
    let (_, timer) = desk.timers.recv_timeout(LIMIT).expect("the check ends");
    desk.until("the failure", |s| {
        matches!(*s.data.link, Link::Unavailable(_))
    });
    timer();
    desk.until("the workspace", |s| s.data.link.is_connected());
    assert!(take_spoken().is_empty());
}

/// Whatever ends an attempt, nothing goes out again: not at once, not with the
/// checks that follow, and not with a window that closes.
#[test]
fn no_end_ever_asks_again_by_itself() {
    let mut another = sample("app-trust-added.json");
    another["entry"]["cdhash"] = json!("f".repeat(40));
    let refused = refusal_of;
    // The service's answer, or none because the connection ends, and what the
    // button is right after, and after a check nobody pressed for.
    let ends: [(&str, Option<Reply>, [&str; 2]); 8] = [
        (
            "declined",
            Some(refused("app-trust-operator-declined.json")),
            [TRUST_BUILD, TRUST_BUILD],
        ),
        (
            "busy",
            Some(refused("app-trust-busy.json")),
            [TRUST_BUILD, TRUST_BUILD],
        ),
        (
            "no presence",
            Some(refused("app-trust-no-presence.json")),
            [TRUST_BUILD, TRUST_BUILD],
        ),
        (
            "not allowed",
            Some(refused("app-trust-caller-not-authorized.json")),
            [CHECK_AGAIN, CHECK_AGAIN],
        ),
        (
            "replaced",
            Some(refused("app-trust-build-changed.json")),
            [CHECK_AGAIN, CHECK_AGAIN],
        ),
        ("lost", None, [CHECK_AGAIN, CHECK_AGAIN]),
        (
            "an answer nobody can read",
            Some(Reply::Body(json!({"op": TRUST}))),
            [CHECK_AGAIN, CHECK_AGAIN],
        ),
        (
            "another build",
            Some(Reply::Body(another)),
            [CHECK_AGAIN, CHECK_AGAIN],
        ),
    ];
    for (name, reply, buttons) in ends {
        let daemon = Daemon::start(untrusted_script());
        let mut desk = Desk::new(&daemon);
        desk.press(Some(SECOND));
        let asked = desk.asked();
        // The window it was pressed in closes, and the other one shows it.
        assert!(desk.rt.request_close_window(SECOND), "{name}");
        frames(&mut desk.rt);
        assert_eq!(desk.button(None).as_deref(), Some(WAITING), "{name}");
        match reply {
            Some(reply) => desk.answer(asked, reply),
            None => {
                daemon.end_connections();
                desk.until("the loss", |s| !s.data.trust.is_waiting());
                // The client would connect again by itself, but the app has
                // no more use for it.
                daemon.wait_for_closed();
            }
        }
        assert_eq!(desk.button(None).as_deref(), Some(buttons[0]), "{name}");
        for check in 2..=4 {
            desk.time_is_up();
            desk.checked(check);
            assert_eq!(desk.button(None).as_deref(), Some(buttons[1]), "{name}");
        }
        desk.no_more(name);
        assert!(crate::gate::take_authorized().is_empty(), "{name}");

        // Check again only reads. It settles what nobody knew, but a build
        // that was replaced stays so.
        if buttons[1] == CHECK_AGAIN {
            desk.press(None);
            desk.checked(5);
            let expected = if name == "replaced" {
                CHECK_AGAIN
            } else {
                TRUST_BUILD
            };
            assert_eq!(desk.button(None).as_deref(), Some(expected), "{name}");
            desk.no_more(name);
            assert!(crate::gate::take_authorized().is_empty(), "{name}");
        }
    }
}

/// The connection that reported the build ends before the press reaches it, so
/// nothing goes out. The client is connected again by then, but that other
/// connection reported nothing. A new check follows, and its button works.
#[test]
fn a_connection_that_dropped_before_the_press_sends_nothing_and_is_replaced() {
    let daemon = Daemon::start(untrusted_script());
    let mut desk = Desk::new(&daemon);
    daemon.end_connections();
    daemon.wait_for("the client should come back", |held| {
        held.connections.len() == 2
    });
    desk.press(None);
    desk.checked(2);
    desk.no_more("a request went out");
    assert_eq!(crate::gate::take_authorized().len(), 1, "the press counted");
    assert!(!desk.rt.state.data.trust.is_waiting());
    assert_eq!(desk.button(None).as_deref(), Some(TRUST_BUILD));
    daemon.wait_for("the old connection should be closed", |held| {
        held.connections[1].over
    });
    desk.press(None);
    desk.asked();
}

/// Between the pointer's going down on the button and coming up, what the
/// person meant can change. Then the press does nothing.
#[test]
fn a_press_held_across_a_change_asks_nothing() {
    type Change = fn(&mut Desk, &Daemon);
    let changes: [(&str, Change); 7] = [
        ("a new check gave the same answer", |desk, _| {
            desk.time_is_up();
            desk.checked(2);
        }),
        ("a new check named another build", |desk, daemon| {
            daemon.held().script.describe =
                described(json!({"dev_build": {"status": "untrusted", "cdhash": "f".repeat(40)}}));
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
            desk.until("the link", |s| s.data.link.is_connected());
        }),
        ("the window moved", |desk, _| {
            desk.rt.update(|s, _| {
                let at = s.windows.get(FIRST).placed.unwrap_or_default();
                crate::gate::placed(s, FIRST, [at[0] + 40., at[1], at[2], at[3]]);
                crate::gate::placed(s, FIRST, at);
            });
        }),
        ("another build took this one's place", |_, _| {
            replace_program()
        }),
        ("a script took the other window over", |desk, _| {
            desk.rt.update(|s, _| {
                let window = *s.windows.ids().last().unwrap();
                s.windows.get_mut(window).gate.look_only();
            });
        }),
    ];
    for (name, change) in changes {
        let daemon = Daemon::start(untrusted_script());
        let mut desk = Desk::new(&daemon);
        desk.down(None);
        change(&mut desk, &daemon);
        desk.up(None);
        desk.nothing_was_asked(name);
    }
}

/// The frame that runs a press first takes what has arrived, and can draw the
/// button anew before the press runs. A key pressed on the button as it was
/// before counts for nothing, whether a check or an attempt has ended.
#[test]
fn a_press_made_as_a_new_answer_comes_in_asks_nothing() {
    let daemon = Daemon::start(untrusted_script());
    let mut desk = Desk::new(&daemon);
    desk.time_is_up();
    let (_, timer) = desk.timers.recv_timeout(LIMIT).unwrap();
    desk.timer = Some(timer);
    desk.key(None, Key::Enter);
    assert_eq!(*desk.rt.state.data.link_try, Some(2));
    desk.nothing_was_asked("a button drawn for an older check");

    let daemon = Daemon::start(untrusted_script());
    let mut desk = Desk::new(&daemon);
    desk.press(None);
    let asked = desk.asked();
    desk.until("the wait", |s| s.data.trust.is_waiting());
    // Declined, just as the person presses Return on the waiting button.
    desk.reply(asked, refusal_of("app-trust-operator-declined.json"));
    std::thread::sleep(Duration::from_millis(200));
    desk.key(None, Key::Enter);
    desk.until("the refusal", |s| !s.data.trust.is_waiting());
    desk.nothing_was_asked("a button the person hadn't seen come back");
}

/// Without the service's word that it compares the hash there is no button,
/// and the connection closes as it does for any other page.
#[test]
fn a_service_that_does_not_offer_it_leaves_the_page_as_it_was() {
    let ops = || sample("hello-ack-subc-ops-macos.json");
    let capabilities = || sample("hello-ack-subc-capabilities-macos.json");
    for (name, service) in [
        (
            "no such capability",
            service(ops(), sample("hello-ack-subc-capabilities-other.json")),
        ),
        (
            "no such request",
            service(sample("hello-ack-subc-ops-other.json"), capabilities()),
        ),
        ("two empty lists", service(json!([]), json!([]))),
        ("a refusal", Reply::Refuse("not_allowed")),
        ("an answer nobody can read", Reply::Body(json!({}))),
    ] {
        let mut script = untrusted_script();
        script.service = service;
        let daemon = Daemon::start(script);
        let mut desk = Desk::new(&daemon);
        assert_eq!(desk.button(None).as_deref(), Some(CHECK_AGAIN), "{name}");
        assert!(rect_of(&desk.rt, COMMAND).is_some(), "{name}");
        daemon.wait_for_closed();
        assert_eq!(daemon.held().asked(), [TRUST_CHECK], "{name}");
    }
}

/// The client describes the connection a second time before trust can be asked
/// for, and sends the hash it is told then. If that isn't the build the page
/// names, the page has no button.
#[test]
fn a_build_described_differently_the_second_time_has_no_button() {
    let mut script = untrusted_script();
    script.at_first = [untrusted()].into();
    script.describe =
        described(json!({"dev_build": {"status": "untrusted", "cdhash": "f".repeat(40)}}));
    let daemon = Daemon::start(script);
    let mut desk = Desk::new(&daemon);
    assert_eq!(desk.button(None).as_deref(), Some(CHECK_AGAIN));
    daemon.wait_for_closed();
    assert_eq!(daemon.held().asked(), [TRUST_CHECK]);
}

/// The connection ends while the service is asked what it offers. The check
/// fails like any other whose connection ends, and the next one has the button.
#[test]
fn a_drop_before_the_offer_is_known_fails_the_check() {
    for cut in [Cut::After(DESCRIBE), Cut::At(SERVICE)] {
        let mut script = untrusted_script();
        script.cut = Some(cut);
        let daemon = Daemon::start(script);
        let mut desk = Desk::starting(&daemon);
        let (_, timer) = desk.timers.recv_timeout(LIMIT).expect("a check should end");
        desk.until("the failure", |s| *s.data.link == ended());
        timer();
        desk.checked(2);
        assert_eq!(desk.button(None).as_deref(), Some(TRUST_BUILD), "{cut:?}");
    }
}

/// The kept connection is none of the app's: nothing reads or follows it, and
/// the next check closes it.
#[test]
fn the_kept_connection_counts_as_no_link() {
    let daemon = Daemon::start(untrusted_script());
    let mut desk = Desk::new(&daemon);
    for check in 2..=3 {
        for _ in 0..8 {
            desk.rt.frame(6.);
        }
        let live = desk.rt.state.live.as_ref().unwrap();
        assert!(live.document_consumer().is_none() && !live.has_opened());
        assert_eq!(desk.rt.state.data.sign_ins_transport_epoch, None);
        assert!(!desk.rt.state.data.link.is_connected());
        desk.time_is_up();
        desk.checked(check);
        let held = daemon.held();
        let over: Vec<_> = held.connections.iter().map(|one| one.over).collect();
        assert_eq!(over.iter().filter(|over| !**over).count(), 1, "{over:?}");
        assert_eq!(held.asked(), vec![TRUST_CHECK; check as usize]);
    }
}

/// A run that only looks, or one a script drives, has the page without the
/// button, and its presses ask for nothing.
#[test]
fn a_run_that_only_looks_has_no_button() {
    let daemon = Daemon::start(untrusted_script());
    let mut desk = Desk::new(&daemon);
    desk.rt.update(|s, _| {
        for window in s.windows.iter_mut() {
            window.gate.look_only();
        }
    });
    frames(&mut desk.rt);
    assert_eq!(desk.button(None).as_deref(), Some(CHECK_AGAIN));
    desk.press(None);
    desk.key(None, Key::Enter);
    desk.nothing_was_asked("a run that only looks");
}

/// The gate refuses a press in a window that has only just become active. The
/// next press counts.
#[test]
fn a_press_the_gate_refuses_asks_nothing() {
    let daemon = Daemon::start(untrusted_script());
    let mut desk = Desk::new(&daemon);
    desk.rt
        .update(|s, _| *s.windows.first_mut().gate = Gate::default());
    desk.press(None);
    assert!(crate::gate::take_authorized().is_empty());
    desk.no_more("a press the gate refused");
    desk.settle_gates();
    desk.press(None);
    desk.asked();
}

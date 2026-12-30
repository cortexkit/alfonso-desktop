//! CortexKit's service restarts under an open Alfonso that it had recognised,
//! on Windows or Linux: the app's own connection comes back by itself, and the
//! service no longer knows this copy. The app has two windows throughout, and
//! `ck` is played back.

use std::rc::Rc;

use alfonso_core::wire::{notes, reviews};

use super::*;
use crate::module_health::recovery::restarted::tests::{
    Asked, quits, recognised_a_minute_ago, state,
};
use crate::module_health::recovery::restarted::{OPEN_AGAIN, stands};

/// How long this copy has to have been recognised, on the window's clock.
const MINUTE: f64 = 60.;

/// A service that recognises this copy.
fn knows_it() -> Script {
    let mut script = ready();
    script.describe = recognised();
    script
}

impl Desk {
    /// The app on its workspace, recognised for `seconds`.
    fn working(daemon: &Daemon, config: Option<&Path>, seconds: f64) -> (Self, Rc<Asked>) {
        let mut desk = Self::connecting(daemon.file(), config);
        let mut asked = None;
        desk.rt.update(|s, _| asked = Some(Asked::stand_in(s)));
        desk.follows(1);
        desk.rt.frame(seconds);
        (desk, asked.unwrap())
    }

    /// Waits until the window knows of the connection numbered `epoch`.
    #[track_caller]
    fn follows(&mut self, epoch: u64) {
        frames_until(&mut self.rt, "the connection", |s| {
            s.data.link.is_connected() && s.data.sign_ins_transport_epoch == Some(epoch)
        });
    }

    /// The service restarts, and answers from now on as one that doesn't know
    /// this copy.
    fn restarts(&mut self, daemon: &Daemon) {
        daemon.held().script.describe = neither();
        daemon.end_connections();
    }

    /// Waits until the window knows that this copy isn't recognised. Neither
    /// before nor after may the page show for a single frame.
    #[track_caller]
    fn refused(&mut self) {
        frames_until(&mut self.rt, "the refusal", |s| {
            assert!(crate::module_health::recovery::shows(s).is_none());
            *s.data.link == Link::Recovery(Recovery::Installed)
        });
    }

    #[track_caller]
    fn asks_ck(&mut self, asked: &Asked) {
        let until = Instant::now() + LIMIT;
        while asked.count() == 0 {
            assert!(Instant::now() < until, "ck was never asked");
            pass(&mut self.rt, 0.);
        }
    }

    fn passes(&mut self) {
        for _ in 0..5 {
            pass(&mut self.rt, 0.);
        }
    }

    /// The page stands in both windows, and only a press on its button opens
    /// the installed copy.
    #[track_caller]
    fn the_page_stands(&mut self, name: &str) {
        self.passes();
        assert!(!self.quits(), "{name}: the app quits");
        for window in [None, Some(SECOND)] {
            self.on(window, |rt| {
                rt.frame(0.);
                rt.frame(0.);
                assert!(rect_of(rt, PRIMARY).is_some(), "{name}");
                assert!(rect_of(rt, OPEN_AGAIN).is_none(), "{name}");
            });
        }
    }
}

/// `ck` was asked exactly once, no press was made, and the answer decides how
/// the installed copy opens.
#[test]
fn alfonso_opens_itself_again_the_way_cks_answer_says() {
    for (answer, asks) in [
        ("started", false),
        ("nothing", true),
        ("failed", true),
        ("waiting", true),
    ] {
        let daemon = Daemon::start(knows_it());
        let (mut desk, asked) = Desk::working(&daemon, None, MINUTE);
        let free = locked(&daemon, &desk);
        desk.restarts(&daemon);
        desk.refused();
        desk.asks_ck(&asked);
        assert!(!desk.quits(), "{answer}: the app quit before the answer");
        asked.answer(Some(&state(answer)));
        frames_until_quit(&mut desk, answer);
        assert!(crate::gate::take_authorized().is_empty(), "{answer}");
        let opened = desk.quit(daemon.file());
        assert_eq!(launched(&opened), asks, "{answer}: {opened:?}");
        if asks {
            only_request(&daemon);
            assert_eq!(*free.lock().unwrap(), [true], "{answer}");
        } else {
            assert!(opened.is_none(), "{answer}");
            assert!(daemon.held().requests(OPEN).is_empty(), "{answer}");
        }
        assert_eq!(asked.count(), 1, "{answer}");
        assert_eq!(asked.at_quit(), 0, "{answer}: ck has just been asked");
        assert_eq!(desk.dials.load(Ordering::SeqCst), 1, "{answer}");
    }
}

#[track_caller]
fn frames_until_quit(desk: &mut Desk, name: &str) {
    let until = Instant::now() + LIMIT;
    while !desk.quits() {
        assert!(Instant::now() < until, "{name}: the app stays open");
        pass(&mut desk.rt, 0.);
    }
}

#[test]
fn without_an_answer_from_ck_the_page_and_its_button_stand() {
    let foreign = json!({"schema": "ck.app.place/v2", "state": "started"});
    for line in [None, Some(foreign), Some(state("a later state"))] {
        let daemon = Daemon::start(knows_it());
        let (mut desk, asked) = Desk::working(&daemon, None, MINUTE);
        desk.restarts(&daemon);
        desk.refused();
        desk.asks_ck(&asked);
        asked.answer(line.as_ref());
        desk.the_page_stands("no answer");
        desk.settle_gates();
        desk.press(None);
        assert_eq!(asked.count(), 2, "a version may wait by now");
        asked.answer(line.as_ref());
        desk.reopens("the button");
        assert!(launched(&desk.quit(daemon.file())));
        only_request(&daemon);
    }
}

#[test]
fn an_unfinished_first_check_does_not_disable_the_next_restart_check() {
    let mut script = ready();
    script.describe = unfinished();
    let daemon = Daemon::start(script);
    let (mut desk, asked) = Desk::working(&daemon, None, MINUTE);
    assert!(!desk.rt.state.data.recognised);
    desk.restarts(&daemon);
    frames_until(
        &mut desk.rt,
        "a restart check or an unchecked catalog",
        |s| {
            *s.data.link == Link::Recovery(Recovery::Installed)
                || daemon
                    .held()
                    .asked()
                    .get(1)
                    .is_some_and(|ops| ops.contains(&CATALOG))
        },
    );
    assert_eq!(
        *desk.rt.state.data.link,
        Link::Recovery(Recovery::Installed)
    );
    assert!(
        !desk.rt.state.data.recognised,
        "a timeout is not recognition"
    );
    desk.the_page_stands("no confirmed recognition");
    assert_eq!(asked.count(), 0);
    assert!(daemon.held().requests(OPEN).is_empty());
}

#[test]
fn a_late_positive_check_starts_the_minute_and_preserves_a_form_on_restart() {
    let mut script = knows_it();
    script.at_first = vec![unfinished(); LOOKED_AT_MOST].into();
    let daemon = Daemon::start(script);
    let (mut desk, asked) = Desk::working(&daemon, None, 0.);
    frames_until(
        &mut desk.rt,
        "recognition after the workspace opened",
        |s| s.data.recognised,
    );
    desk.rt.frame(MINUTE);
    desk.rt
        .update(|s, _| crate::dialog::new_room::open(s, crate::state::FIRST));
    desk.passes();
    desk.restarts(&daemon);
    desk.refused();
    desk.passes();
    assert!(stands(&desk.rt.state));
    assert!(desk.rt.state.windows.first().dialog.is_some());
    assert_eq!(asked.count(), 0);
    desk.rt.update(crate::dialog::close);
    pass(&mut desk.rt, 6.);
    desk.asks_ck(&asked);
    assert_eq!(asked.count(), 1);
}

#[test]
fn a_copy_recognised_for_less_than_a_minute_gets_the_page() {
    let daemon = Daemon::start(knows_it());
    let (mut desk, asked) = Desk::working(&daemon, None, MINUTE - 1.);
    desk.restarts(&daemon);
    frames_until(&mut desk.rt, "the page", |s| {
        *s.data.link == Link::Recovery(Recovery::Installed)
    });
    desk.the_page_stands("less than a minute");
    assert_eq!(asked.count(), 0);
}

/// The next process starts with nothing: the service doesn't recognise it
/// either, and it stays on its page however long it runs.
#[test]
fn the_next_copy_that_isnt_recognised_makes_no_second_round() {
    let daemon = Daemon::start(ready());
    let mut desk = Desk::new(daemon.file(), None);
    let mut asked = None;
    desk.rt.update(|s, _| asked = Some(Asked::stand_in(s)));
    desk.rt.frame(2. * MINUTE);
    desk.the_page_stands("the first answer");
    desk.time_is_up();
    desk.checked(2);
    desk.the_page_stands("the second answer");
    assert_eq!(asked.unwrap().count(), 0);
}

/// Once in this process, also when its quit didn't happen or the service
/// restarts once more.
#[test]
fn it_happens_once_in_this_process() {
    let daemon = Daemon::start(knows_it());
    let (mut desk, asked) = Desk::working(&daemon, None, MINUTE);
    desk.restarts(&daemon);
    desk.refused();
    desk.asks_ck(&asked);
    asked.answer(Some(&state("nothing")));
    frames_until_quit(&mut desk, "the first round");
    desk.rt.shell_request = None;
    for _ in 0..3 {
        desk.rt.frame(1. / 60.);
    }
    desk.the_page_stands("the quit was taken back");

    daemon.end_connections();
    frames_until(&mut desk.rt, "the return", |s| {
        s.data.sign_ins_transport_epoch == Some(3)
    });
    desk.rt.frame(2. * MINUTE);
    desk.the_page_stands("one more restart");
    assert_eq!(asked.count(), 1);
    assert!(desk.quit(daemon.file()).is_none(), "a quit by hand");
    assert!(daemon.held().requests(OPEN).is_empty());
}

#[test]
fn only_a_confirmed_replacement_ends_the_local_approval_watches() {
    let daemon = Daemon::start(knows_it());
    let (mut desk, asked) = Desk::working(&daemon, None, MINUTE);
    let (sender, receiver) =
        tokio::sync::watch::channel(alfonso_core::wire::consent::Features::default());
    desk.rt.update(|s, _| s.data.settings_cards_follow(sender));
    daemon.end_connections();
    desk.follows(2);
    daemon.wait_for("the recognised connection's catalog", |held| {
        held.asked()[1].contains(&CATALOG)
    });
    assert!(receiver.has_changed().is_ok());
    desk.restarts(&daemon);
    desk.refused();
    assert!(
        receiver.has_changed().is_err(),
        "approval watch still owns its retry channel"
    );
    let held = daemon.held();
    let requests = held.asked();
    assert!(requests[2].contains(&DESCRIBE));
    assert!(
        !requests[2].contains(&CATALOG),
        "the catalog would start another approval watch"
    );
    drop(held);
    desk.asks_ck(&asked);
    assert_eq!(asked.count(), 1);
}

/// A short drop, or a restart after which the service still knows this copy,
/// is asked about, and nothing shows it.
#[test]
fn a_copy_recognised_again_never_blinks() {
    let daemon = Daemon::start(knows_it());
    let (mut desk, asked) = Desk::working(&daemon, None, MINUTE);
    for return_to in [2, 3] {
        daemon.end_connections();
        let until = Instant::now() + LIMIT;
        while daemon.held().requests(DESCRIBE).len() < return_to {
            assert!(Instant::now() < until, "it was never asked again");
            pass(&mut desk.rt, 0.);
            assert!(desk.rt.state.data.link.is_connected());
        }
        desk.follows(return_to as u64);
        for _ in 0..20 {
            pass(&mut desk.rt, 0.);
            std::thread::sleep(Duration::from_millis(1));
            assert!(desk.rt.state.data.link.is_connected());
            assert!(!stands(&desk.rt.state));
        }
    }
    assert!(daemon.held().requests(LAUNCH).is_empty());
    assert_eq!((asked.count(), desk.quits()), (0, false));
}

/// An answer that fails is asked for a few times at most, and nothing comes of
/// it. The next return asks afresh.
#[test]
fn answers_that_fail_decide_nothing() {
    for describe in [unreadable(), refused()] {
        let daemon = Daemon::start(knows_it());
        let (mut desk, asked) = Desk::working(&daemon, None, MINUTE);
        daemon.held().script.describe = describe;
        daemon.end_connections();
        desk.follows(2);
        for _ in 0..200 {
            pass(&mut desk.rt, 0.);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(desk.rt.state.data.link.is_connected());
        let times = daemon.held().requests(DESCRIBE).len();
        assert!((2..=5).contains(&times), "asked {times} times");
        assert!(!desk.quits());

        desk.restarts(&daemon);
        desk.refused();
        desk.asks_ck(&asked);
    }
}

/// The service forgot this copy and can't open the installed one either. The
/// windows say so, nothing goes out that every module would refuse, and as soon
/// as the service can open Alfonso, it opens itself again.
#[test]
fn a_copy_that_cant_be_opened_again_says_so_until_it_can() {
    let daemon = Daemon::start(knows_it());
    let (mut desk, asked) = Desk::working(&daemon, None, MINUTE);
    daemon.held().script.launch = launch("index_missing");
    desk.restarts(&daemon);
    frames_until(&mut desk.rt, "the page", |s| s.data.copy_refused.is_some());
    desk.passes();
    assert!(desk.rt.state.data.link.is_connected());
    assert!(!desk.quits());
    assert_eq!(asked.count(), 0);
    for window in [None, Some(SECOND)] {
        desk.on(window, |rt| {
            rt.frame(0.);
            rt.frame(0.);
            assert!(rect_of(rt, crate::module_health::copy_refused::REFUSED).is_some());
        });
    }
    assert!(desk.rt.state.live.as_ref().unwrap().consumer.asking());

    daemon.held().script.launch = launch("ready_release");
    desk.refused();
    assert!(desk.rt.state.data.copy_refused.is_none());
    desk.asks_ck(&asked);
}

/// The same answer as the service is only starting: nothing shows it.
#[test]
fn a_copy_turned_away_once_and_known_again_keeps_its_windows() {
    let daemon = Daemon::start(knows_it());
    let (mut desk, asked) = Desk::working(&daemon, None, MINUTE);
    {
        let mut held = daemon.held();
        held.script.launch = launch("index_missing");
        held.script.at_first = vec![neither()].into();
    }
    daemon.end_connections();
    desk.follows(2);
    let until = Instant::now() + LIMIT;
    while desk.rt.state.live.as_ref().unwrap().consumer.asking() {
        assert!(Instant::now() < until, "it was never asked again");
        pass(&mut desk.rt, 0.);
        std::thread::sleep(Duration::from_millis(1));
        assert!(desk.rt.state.data.copy_refused.is_none());
    }
    desk.passes();
    assert!(desk.rt.state.data.link.is_connected());
    assert_eq!((asked.count(), desk.quits()), (0, false));
}

/// A pending check must let the catalog open after the initial requests.
/// Only the later, definitive answer can send the app to the restart page.
#[test]
fn a_service_still_looking_after_its_restart_is_asked_until_it_has_looked() {
    let daemon = Daemon::start(knows_it());
    let (mut desk, asked) = Desk::working(&daemon, None, MINUTE);
    daemon.held().script.at_first = vec![unfinished(); LOOKED_AT_MOST].into();
    desk.restarts(&daemon);
    desk.refused();
    let held = daemon.held();
    let requests = held.asked();
    let second = &requests[1];
    let catalog = second
        .iter()
        .position(|op| *op == CATALOG)
        .expect("the workspace stayed open");
    assert_eq!(
        second[..catalog]
            .iter()
            .filter(|op| **op == DESCRIBE)
            .count(),
        LOOKED_AT_MOST
    );
    assert!(!second[..catalog].contains(&LAUNCH));
    assert_eq!(
        second[catalog..]
            .iter()
            .filter(|op| **op == DESCRIBE)
            .count(),
        1
    );
    assert_eq!(held.requests(LAUNCH).len(), 1);
    drop(held);
    desk.asks_ck(&asked);
    assert_eq!(asked.count(), 1);
}

#[test]
fn a_check_that_finishes_before_the_catalog_recovers_immediately() {
    let daemon = Daemon::start(knows_it());
    let (mut desk, asked) = Desk::working(&daemon, None, MINUTE);
    daemon.held().script.at_first = vec![unfinished(); 3].into();
    desk.restarts(&daemon);
    desk.refused();
    assert!(!daemon.held().asked()[1].contains(&CATALOG));
    desk.asks_ck(&asked);
}

/// A message on its way as the service restarts keeps its id and its words.
/// The returned connection is refused before the message could go again, so no
/// module can refuse it for good, and the next copy of Alfonso sends it.
#[test]
fn a_message_on_its_way_goes_out_once_alfonso_opened_again() {
    let sent = |daemon: &Daemon| {
        let held = daemon.held();
        held.requests(CHAT_SEND)
            .iter()
            .map(|body| body["params"]["clientMessageId"].clone())
            .collect::<Vec<_>>()
    };
    let mut script = knows_it();
    script.cut = Some(Cut::At(CHAT_SEND));
    let daemon = Daemon::start(script);
    let (live, _timers, _) = live(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    let mut rt = window(live);
    let folder = daemon.folder.join("config");
    std::fs::create_dir_all(&folder).unwrap();
    let mut asked = None;
    rt.update(|s, _| {
        asked = Some(Asked::stand_in(s));
        // The message can go as soon as there is a link.
        recognised_a_minute_ago(s);
        *s.drafts = DraftsFile::open(Some(&folder));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    let asked = asked.unwrap();
    frames_until(&mut rt, "the link", |s| s.data.link.is_connected());
    // The service is gone with the message, and doesn't know this copy when it
    // is back.
    daemon.held().script.describe = neither();
    let until = Instant::now() + LIMIT;
    while sent(&daemon).is_empty() {
        assert!(Instant::now() < until, "the message never went");
        pass(&mut rt, 6.);
    }
    frames_until(&mut rt, "the refusal", |s| {
        *s.data.link == Link::Recovery(Recovery::Installed)
    });
    for _ in 0..12 {
        pass(&mut rt, 6.);
    }
    assert_eq!(
        sent(&daemon),
        ["message-1"],
        "it went to the restarted service"
    );
    let held = rt.state.data.outbox.get("message-1").expect("it is kept");
    assert_eq!(held.text, "Still here");
    assert_eq!(asked.count(), 1, "{:?}", *rt.state.restarted);
    asked.answer(Some(&state("nothing")));
    for _ in 0..5 {
        pass(&mut rt, 0.);
    }
    assert!(
        quits(&rt),
        "a message on its way doesn't hold Alfonso open: {:?}",
        *rt.state.restarted
    );
    rt.request_quit(QuitReason::User);
    drop(rt);

    daemon.held().script.describe = recognised();
    let file = DraftsFile::open(Some(&folder));
    let kept = file.sent().get("agent-1").expect("the message was saved");
    let kept = serde_json::to_value(kept).unwrap();
    assert_eq!(
        (&kept[0]["id"], &kept[1]),
        (&json!("message-1"), &Value::Null)
    );
    let (live, _timers, _) = super::super::live(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    let mut rt = window(live);
    frames_until(&mut rt, "the link", |s| s.data.link.is_connected());
    let until = Instant::now() + LIMIT;
    while sent(&daemon).len() < 2 {
        assert!(Instant::now() < until, "the next copy never sent it");
        pass(&mut rt, 6.);
    }
    assert_eq!(sent(&daemon), ["message-1", "message-1"]);
}

/// Until the returned service has said whether it knows this copy, a chat
/// message and a room post that are due wait, and both go at once if it does.
#[test]
fn messages_wait_for_the_services_word_on_this_copy() {
    let daemon = Daemon::start(knows_it());
    let sends = || {
        let held = daemon.held();
        let sent = |op| held.requests(op).len();
        (sent(CHAT_SEND), sent(ROOM_POST))
    };
    let (live, _timers, _) = live(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    let mut rt = window(live);
    frames_until(&mut rt, "the link", |s| s.data.link.is_connected());
    daemon.held().script.describe = Reply::Never;
    daemon.end_connections();
    frames_until(&mut rt, "the question", |_| {
        daemon.held().requests(DESCRIBE).len() == 2
    });
    assert_eq!(sends(), (0, 0), "not due yet");
    for _ in 0..20 {
        // Longer than the five seconds between a message's own tries.
        pass(&mut rt, 6.);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(sends(), (0, 0), "they went before the answer");

    daemon.held().script.describe = recognised();
    daemon.end_connections();
    // No time passes, so nothing but the answer sends them.
    frames_until(&mut rt, "both messages", |_| sends() == (1, 1));
}

/// What is typed to a Fonso, a room, in an answer or in a note is saved while
/// it is typed: it doesn't hold Alfonso open, and the next copy finds it.
#[test]
fn words_that_are_saved_while_typed_hold_nothing_up_and_are_there_again() {
    let daemon = Daemon::start(knows_it());
    let config = daemon.folder.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let (mut desk, asked) = Desk::working(&daemon, Some(&config), MINUTE);
    let words = [
        ("chat", "A message"),
        ("room-1", "A post"),
        ("ask-1", "An answer"),
    ];
    desk.rt.update(|s, _| {
        *s.drafts = DraftsFile::open(Some(&config));
        for (key, text) in words {
            s.drafts.set_text(key, text.into());
        }
        let subject = reviews::Subject::Review {
            review: "review-1".into(),
            agent: "agent-1".into(),
        };
        let mut notes = notes::Notes::new(subject);
        let reason = Some("A note".to_owned());
        assert!(notes.mark("review-1", "note-1", reviews::MarkState::WontFix, reason));
        s.drafts.set_notes("notes/plan", notes);
    });
    desk.restarts(&daemon);
    desk.refused();
    desk.asks_ck(&asked);
    assert_eq!(asked.count(), 1);
    asked.answer(Some(&state("nothing")));
    frames_until_quit(&mut desk, "typed words");
    assert!(launched(&desk.quit(daemon.file())));
    let file = std::fs::read_to_string(config.join(alfonso_core::drafts::FILE)).unwrap();
    for text in words.map(|(_, text)| text).into_iter().chain(["A note"]) {
        assert!(file.contains(text), "{text}: {file}");
    }
}

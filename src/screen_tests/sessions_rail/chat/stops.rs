//! Stop in a quick session's chat: offered only while the chat's details
//! grant it (`sender.interrupt`) and a turn runs; held, never pressed; a
//! completed hold sends the one recorded `session.stop`, and nothing else
//! sends anything.

use serde_json::json;

use super::sends::next_id;
use super::*;
use crate::source::quick_sessions::chats;
use crate::source::quick_sessions::chats::stop::STOP;

/// The run the recordings stop.
const RUN: &str = "run-quick";

/// Holds the pointer down on Stop for `seconds`, then lets go.
fn hold(rig: &mut Rig, seconds: f32) {
    let rect = crate::screen_tests::rect_of(&rig.rt, STOP).expect("Stop drawn");
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rig.rt.pointer_down(x, y);
    let frames = (seconds / 0.05).ceil() as usize;
    for _ in 0..frames {
        rig.rt.frame(0.05);
    }
    rig.rt.pointer_up(x, y);
    settle(&mut rig.rt, 2);
}

/// Every method `recorder` carried, reads and watches included.
fn methods(recorder: &Recorder) -> Vec<String> {
    recorder
        .take_captured()
        .into_iter()
        .map(|got| {
            let body: Value = serde_json::from_slice(&got.body).unwrap();
            body["method"].as_str().unwrap().to_owned()
        })
        .collect()
}

#[test]
fn stop_offered_by_the_details_sends_the_recorded_stop_after_a_whole_hold() {
    for runner in RUNNERS {
        let Chat {
            mut rig, a, chat, ..
        } = opened(runner, Archive::ChatV1);
        assert!(
            element(&rig.rt, STOP).is_none(),
            "{runner:?}: Stop with no turn running"
        );
        running(&mut rig, &a, &chat, RUN);
        rig.until("Stop offered", |rig| element(&rig.rt, STOP).is_some());
        a.take_captured();
        next_id(&mut rig, "quick-stop");
        let recorded = a
            .script
            .queue_reply(Archive::ChatV1, &runner.sample("04-stop"));
        in_front(&mut rig.rt);
        settle_gate(&mut rig.rt);
        crate::gate::take_authorized();
        hold(&mut rig, 2.);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while matches!(
            chats::stop::asked(&rig.rt.state, &chat),
            None | Some(chats::stop::Asking::Stopping)
        ) {
            assert!(
                std::time::Instant::now() < deadline,
                "{runner:?}: no stop answered; offered {:?}, carried {:?}",
                chats::stop::offered(&rig.rt.state, &chat),
                a.take_captured()
                    .iter()
                    .map(|got| String::from_utf8_lossy(&got.body).into_owned())
                    .collect::<Vec<_>>(),
            );
            rig.rt.frame(1. / 60.);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(
            chats::stop::asked(&rig.rt.state, &chat),
            Some(&chats::stop::Asking::Done),
            "{runner:?}"
        );
        let sent = writes(&a);
        assert_eq!(sent.len(), 1, "{runner:?}: one stop");
        assert_eq!(
            json!({"method": sent[0].0, "params": sent[0].1}),
            for_chat(recorded, &chat),
            "{runner:?}"
        );
        assert_eq!(
            crate::gate::take_authorized(),
            [chats::stop::operation(&chat, RUN)]
        );
        rig.settle();
        assert!(
            methods(&a)
                .iter()
                .all(|method| method != "sender.interrupt"),
            "a call named sender.interrupt"
        );
    }
}

/// The person's own pointer is asked nothing, as in a Fonso's chat. A key with
/// no physical code behind it can come from a program: the person confirms
/// that first, and the same key held once more stops the turn.
#[test]
fn screen_reader_stop_keeps_focus_when_the_computer_asks_for_another_press() {
    use crate::source::screen_reader::played;

    let enter = || KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    for by_key in [false, true] {
        let Chat {
            mut rig, a, chat, ..
        } = opened(Runner::ModelRunner, Archive::ChatV1);
        running(&mut rig, &a, &chat, RUN);
        rig.until("Stop offered", |rig| element(&rig.rt, STOP).is_some());
        played::begin_on_its_link(&mut rig.rt);
        a.take_captured();
        a.script
            .queue_reply(Archive::ChatV1, "model-runner-04-stop");
        let ready = |rig: &mut Rig| {
            in_front(&mut rig.rt);
            settle_gate(&mut rig.rt);
        };
        ready(&mut rig);
        if by_key {
            let held = |rig: &mut Rig| {
                super::super::focus(&mut rig.rt, STOP);
                rig.rt.key(enter());
                for _ in 0..40 {
                    rig.rt.frame(0.05);
                }
                rig.rt.key_up(enter());
                settle(&mut rig.rt, 2);
            };
            held(&mut rig);
            assert_eq!(played::questions(&rig.rt), ["Stop the reply"]);
            assert!(writes(&a).is_empty(), "nothing goes before the answer");
            // A system prompt may take the keyboard off the pressed control.
            rig.rt.update(|_, tx| tx.blur());
            played::answer(&mut rig.rt, true);
            assert!(played::says_to_press_again(&rig.rt));
            assert!(
                rig.rt
                    .elements()
                    .iter()
                    .any(|el| el.focused && el.key.as_deref() == Some(STOP))
            );
            let line = "Confirmed. Press it again.";
            assert!(drawn_text(&rig.rt, line), "said to a screen reader alone");
            held(&mut rig);
            assert!(!drawn_text(&rig.rt, line), "still asks for the press");
        } else {
            hold(&mut rig, 2.);
            assert_eq!(played::questions(&rig.rt), [""; 0]);
        }
        rig.until("the stop sent", |rig| {
            chats::stop::asked(&rig.rt.state, &chat).is_some()
        });
        assert_eq!(writes(&a).len(), 1, "by key: {by_key}");
    }
}

/// A window a script drives stops nothing: a whole hold there passes no gate.
#[test]
fn a_look_only_window_stops_nothing() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    running(&mut rig, &a, &chat, RUN);
    rig.until("Stop offered", |rig| element(&rig.rt, STOP).is_some());
    a.take_captured();
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-04-stop");
    in_front(&mut rig.rt);
    settle_gate(&mut rig.rt);
    crate::gate::take_authorized();
    rig.rt.update(|s, _| s.windows.first_mut().gate.look_only());
    hold(&mut rig, 2.);
    rig.settle();
    assert!(writes(&a).is_empty(), "a look-only window stopped the turn");
    let authorized = crate::gate::take_authorized();
    assert!(authorized.is_empty(), "authorized {authorized:?}");
}

#[test]
fn a_short_or_cancelled_hold_sends_nothing() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    running(&mut rig, &a, &chat, RUN);
    rig.until("Stop offered", |rig| element(&rig.rt, STOP).is_some());
    a.take_captured();
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-04-stop");
    in_front(&mut rig.rt);
    settle_gate(&mut rig.rt);
    // Let go too soon.
    hold(&mut rig, 0.5);
    rig.settle();
    assert!(writes(&a).is_empty(), "a short hold stopped the turn");

    // Held long enough, but the window leaves the front meanwhile.
    in_front(&mut rig.rt);
    settle_gate(&mut rig.rt);
    let rect = crate::screen_tests::rect_of(&rig.rt, STOP).unwrap();
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rig.rt.pointer_down(x, y);
    for _ in 0..10 {
        rig.rt.frame(0.05);
    }
    rig.rt.update(|s, tx| crate::gate::focus(s, false, tx));
    for _ in 0..40 {
        rig.rt.frame(0.05);
    }
    rig.rt.pointer_up(x, y);
    rig.settle();
    assert!(writes(&a).is_empty(), "a cancelled hold stopped the turn");
}

#[test]
fn stop_held_by_its_key_sends_the_stop_once() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::OpenCode, Archive::ChatV1);
    running(&mut rig, &a, &chat, RUN);
    rig.until("Stop offered", |rig| element(&rig.rt, STOP).is_some());
    a.take_captured();
    next_id(&mut rig, "quick-stop");
    let recorded = a.script.queue_reply(Archive::ChatV1, "opencode2-04-stop");
    in_front(&mut rig.rt);
    settle_gate(&mut rig.rt);
    super::super::focus(&mut rig.rt, STOP);
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    rig.rt.key(enter.clone());
    for _ in 0..40 {
        rig.rt.frame(0.05);
    }
    rig.rt.key_up(enter);
    rig.until("the stop sent", |rig| {
        chats::stop::asked(&rig.rt.state, &chat).is_some()
    });
    rig.settle();
    let sent = writes(&a);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        json!({"method": sent[0].0, "params": sent[0].1}),
        for_chat(recorded, &chat)
    );
}

/// Details that don't grant the right to stop offer no Stop, whatever the
/// turn does.
#[test]
fn no_stop_without_the_details_grant() {
    let Chat { mut rig, a, chat } = opened(Runner::ModelRunner, Archive::ChatV1);
    let ungranted = chat.clone();
    rig.rt.update(move |s, _| {
        s.data.quick_sessions.chats.set_details(
            &ungranted,
            chats::details::Details {
                sender: Some(alfonso_core::wire::transcript::Sender {
                    interrupt: false,
                    stop_all: None,
                    modes: vec!["idle_start".into()],
                    promote: false,
                    take_back: false,
                    retry_unsent: None,
                }),
                attachments: None,
            },
        );
    });
    running(&mut rig, &a, &chat, RUN);
    rig.settle();
    assert_eq!(working(&rig.rt).len(), 1, "the turn's Working line");
    assert!(element(&rig.rt, STOP).is_none(), "Stop with no grant");
}

/// Every Working line drawn.
fn working(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .filter(|text| text.starts_with("Working"))
        .collect()
}

/// A turn that runs with nothing of it in the rows yet: the rows say it
/// works once, and the message box has the one Stop.
#[test]
fn a_busy_chat_says_it_works_once() {
    let Chat { mut rig, a, chat } = opened(Runner::ModelRunner, Archive::ChatV1);
    running(&mut rig, &a, &chat, RUN);
    rig.until("Stop offered", |rig| element(&rig.rt, STOP).is_some());
    let working = working(&rig.rt);
    assert_eq!(working.len(), 1, "{working:?}");
    let stops = rig
        .rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.label.as_deref() == Some("Hold to stop"))
        .count();
    assert_eq!(stops, 1, "Stop buttons");
}

use alfonso_core::drafts::{Draft, ask_key};
use alfonso_core::gate::Gate;
use alfonso_core::model::ClosedAsk;
use alfonso_core::wire::conn::{PairedError, PairedFailure};
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode};

use super::*;
use crate::dialog::one_holder::By;
use crate::panes::ask_dialog;
use crate::screen_tests::{physical_return, rect_of};

const ID: &str = "ask-open-again-answered";
const GET: &str = "ask.get";
const REOPEN: &str = "ask.reopen";
const PARK: &str = "ask.keep_for_later";
const OPEN_BUTTON: &str = "ask-open-again";
const PARK_BUTTON: &str = "keep-for-later";

macro_rules! reply {
    ($name:literal) => {
        json_of(include_str!(concat!(
            "../../../../fixtures/ask-open-again-v1/",
            $name,
            ".json"
        )))["reply"]
            .clone()
    };
}

fn rig(offers: bool, modern: bool) -> (Paired, Arc<Recorder>) {
    let recorder = computer(&[&focus_agent()]);
    if offers {
        recorder.offer(&[Op::CoreAskReopen, Op::CoreAskKeepForLater]);
    } else {
        recorder.offer(&[Op::AgentMoves]);
    }
    lists_asks(&recorder, &json!({"result":[]}));
    let mut closed = reply!("get-closed");
    if !modern {
        closed["result"]
            .as_object_mut()
            .unwrap()
            .remove("reopenable");
    }
    recorder.reply_when(GET, json!({"requestID":ID}), bytes(&closed));
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&recorder))],
            (WORKSHOP_BOX, "Workshop"),
        );
    });
    w.until("the holder’s question catalog", |rt| {
        rt.state
            .data
            .offers_question_write(WORKSHOP, Op::CoreAskReopen)
            == Some(offers)
    });
    let agent = w.agent.clone();
    w.rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.drafts.set(
            &ask_key(ID, "answer"),
            Draft {
                text: "Unsent draft".into(),
                ..Draft::default()
            },
        );
        let row = ClosedAsk {
            id: ID.into(),
            question: "Which name should we ship?".into(),
            outcome: "answered".into(),
            answer: Some("Settings".into()),
            closed_at: 20_000,
            revision: Some(1),
            reopenable: modern.then_some(true),
            ..ClosedAsk::default()
        };
        assert!(
            ask_dialog::open_closed(s, By::Itself(s.windows.first_id()), &agent, &row).is_some()
        );
    });
    w.until("the whole closed question", |rt| {
        ask_dialog::landed_read(&rt.state, rt.state.windows.first_id()).is_some()
    });
    (w, recorder)
}

fn key(rt: &mut Runtime<App>, letter: char, code: PhysicalKeyCode) {
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: code,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent {
                key: Key::Text(letter.to_string()),
                mods: Mods::default(),
            },
            Some(letter),
        );
        rt.frame(0.);
    }
}

fn click(rt: &mut Runtime<App>, control: &str) {
    let [x, y, w, h] = rect_of(rt, control).unwrap();
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.pointer_up(x + w / 2., y + h / 2.);
    rt.frame(0.);
}

fn open_row(recorder: &Recorder, agent: &str, mut record: Value) {
    record["result"]["requestID"] = json!(ID);
    record["result"]["askerAgentID"] = json!(agent);
    recorder.replace_reply_when(GET, json!({"requestID":ID}), &bytes(&record));
}

fn successful(recorder: &Recorder, mut reply: Value) {
    reply["result"]["id"] = json!(ID);
    recorder.reply(REOPEN, bytes(&reply));
}

fn expect_write(w: &Paired, recorder: &Recorder, method: &str, params: Value) {
    let requests: Vec<_> = recorder
        .asked()
        .into_iter()
        .filter(|ask| ask.write)
        .collect();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0].method, method);
    assert_eq!(requests[0].params, params);
    assert!(writes(&w.here).is_empty());
}

#[test]
fn reopen_after_an_answer_dismissal_silence_or_form_uses_one_checked_write() {
    for (response, get, line) in [
        (
            reply!("reopen-answer"),
            reply!("get-reopened"),
            "You answered this before: “Settings”",
        ),
        (
            reply!("reopen-person-dismissal"),
            reply!("get-reopened"),
            "This was dismissed before",
        ),
        (
            reply!("reopen-asker-dismissal"),
            reply!("get-reopened"),
            "This was dismissed before",
        ),
        (
            reply!("reopen-silence"),
            reply!("get-reopened"),
            "Nobody answered in time, so “Keep the existing name” was taken",
        ),
        (
            reply!("reopen-form"),
            reply!("get-reopened-form"),
            "You answered this before",
        ),
    ] {
        let (mut w, recorder) = rig(true, true);
        let mut get = get;
        get["result"]["previous"] = response["result"]["previous"].clone();
        open_row(&recorder, &w.agent, get);
        successful(&recorder, response);
        assert!(rect_of(&w.rt, OPEN_BUTTON).is_some());
        assert!(rect_of(&w.rt, PARK_BUTTON).is_some());
        key(&mut w.rt, 'o', PhysicalKeyCode::KeyO);
        w.until("the reopened question and its previous outcome", |rt| {
            drawn(rt, line) && rt.state.model.asks.iter().any(|ask| ask.id == ID)
        });
        assert!(rect_of(&w.rt, OPEN_BUTTON).is_none());
        expect_write(&w, &recorder, REOPEN, json!({"id":ID,"revision":1}));
        assert_eq!(
            w.rt.state.drafts.get(&ask_key(ID, "answer")).unwrap().text,
            "Unsent draft"
        );
    }
}

#[test]
fn park_a_closed_question_then_unpark_names_each_revision() {
    let (mut w, recorder) = rig(true, true);
    key(&mut w.rt, 'k', PhysicalKeyCode::KeyK);
    w.until("the optional parking note", |rt| {
        rect_of(rt, "keep-for-later-note").is_some()
    });
    assert!(writes(&recorder).is_empty());
    // Typing the shortcut letters in a field writes only the note.
    key(&mut w.rt, 'o', PhysicalKeyCode::KeyO);
    key(&mut w.rt, 'k', PhysicalKeyCode::KeyK);
    let mut parked = reply!("park-closed");
    parked["result"]["id"] = json!(ID);
    parked["result"]["kept_for_later"]["note"] = json!("ok");
    recorder.reply(PARK, bytes(&parked));
    let mut open = reply!("get-reopened");
    open["result"]["kept_for_later"] = parked["result"]["kept_for_later"].clone();
    open_row(&recorder, &w.agent, open);
    physical_return(&mut w.rt);
    w.until("the parked question with Unpark", |rt| {
        rect_of(rt, "stop-keeping").is_some()
    });
    expect_write(
        &w,
        &recorder,
        PARK,
        json!({"id":ID,"revision":1,"note":"ok"}),
    );

    recorder.replace_reply_when(PARK, json!({}), br#"{"result":{"kept_for_later":null}}"#);
    click(&mut w.rt, "stop-keeping");
    w.until("the checked Unpark", |_| {
        recorder
            .asked()
            .iter()
            .any(|ask| ask.write && ask.params == json!({"id":ID,"revision":2,"note":null}))
    });
}

#[test]
fn reopen_refusals_show_the_recorded_reason_or_the_current_question() {
    for (response, line, read_back) in [
        (
            reply!("refused-stale"),
            "This question has changed. Look at it again.",
            true,
        ),
        (
            reply!("refused-asker-gone"),
            "The Fonso who asked is gone, so the question can’t be opened again.",
            false,
        ),
        (reply!("refused-not-found"), "This question is gone.", false),
        (
            reply!("refused-not-user"),
            "Only a question to the person can be opened again.",
            false,
        ),
        (
            reply!("refused-not-closed"),
            "You answered this before: “Settings”",
            true,
        ),
    ] {
        let (mut w, recorder) = rig(true, true);
        let open = response["code"] == "ask_not_closed";
        if open {
            open_row(&recorder, &w.agent, reply!("get-reopened"));
        } else if read_back {
            let mut closed = reply!("get-closed");
            closed["result"]["revision"] = json!(2);
            recorder.replace_reply_when(GET, json!({"requestID":ID}), &bytes(&closed));
        }
        recorder.refuse_when(REOPEN, json!({}), &bytes(&response));
        click(&mut w.rt, OPEN_BUTTON);
        w.until("the reopened question or reason", |rt| drawn(rt, line));
        assert_eq!(w.rt.state.model.asks.iter().any(|ask| ask.id == ID), open);
        let reads = recorder
            .asked()
            .iter()
            .filter(|ask| ask.method == GET && ask.params["requestID"] == ID)
            .count();
        assert_eq!(reads, if read_back { 2 } else { 1 });
        expect_write(&w, &recorder, REOPEN, json!({"id":ID,"revision":1}));
    }
}

#[test]
fn a_lost_reopen_or_park_answer_is_read_back_but_never_sent_again() {
    for (park, taken) in [(false, false), (false, true), (true, false), (true, true)] {
        let (mut w, recorder) = rig(true, true);
        let method = if park { PARK } else { REOPEN };
        recorder.answer_when(
            method,
            json!({}),
            Err(PairedError::Failed(PairedFailure::TimedOut)),
        );
        if taken {
            let mut open = reply!("get-reopened");
            if park {
                open["result"]["kept_for_later"] = json!({"at_ms":46_000});
            }
            open_row(&recorder, &w.agent, open);
        }
        if park {
            click(&mut w.rt, PARK_BUTTON);
            w.until("the note field", |rt| {
                rect_of(rt, "keep-for-later-note").is_some()
            });
            physical_return(&mut w.rt);
        } else {
            click(&mut w.rt, OPEN_BUTTON);
        }
        w.until("what the readback found", |rt| {
            if taken {
                rt.state
                    .model
                    .asks
                    .iter()
                    .any(|ask| ask.id == ID && ask.kept.is_some() == park)
                    && rect_of(rt, "ask-previous").is_some()
            } else {
                drawn(rt, "Alfonso couldn’t confirm it. Try again.")
                    && rect_of(rt, OPEN_BUTTON).is_some()
            }
        });
        expect_write(&w, &recorder, method, json!({"id":ID,"revision":1}));
    }
}

#[test]
fn an_old_service_or_a_paired_catalog_that_lacks_the_writes_offers_neither_button() {
    for (offers, modern) in [(true, false), (false, true)] {
        let (mut w, recorder) = rig(offers, modern);
        assert!(rect_of(&w.rt, OPEN_BUTTON).is_none());
        assert!(rect_of(&w.rt, PARK_BUTTON).is_none());
        key(&mut w.rt, 'o', PhysicalKeyCode::KeyO);
        key(&mut w.rt, 'k', PhysicalKeyCode::KeyK);
        assert!(writes(&recorder).is_empty());
    }
}

#[test]
fn a_second_window_cannot_send_the_same_closed_question_while_it_opens_again() {
    let (mut w, recorder) = rig(true, true);
    successful(&recorder, reply!("reopen-answer"));
    open_row(&recorder, &w.agent, reply!("get-reopened"));
    let resume = recorder.pause_reply(REOPEN);
    click(&mut w.rt, OPEN_BUTTON);
    w.until("the one reopen request is on its way", |_| {
        !writes(&recorder).is_empty()
    });

    crate::windows::let_tests_open_windows();
    w.rt.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    w.until("the new window", |rt| !rt.shared_window_keys().is_empty());
    let agent = w.agent.clone();
    w.rt.update(move |s, _| {
        let first = s.windows.first_id();
        let second = s.windows.ids().into_iter().find(|id| *id != first).unwrap();
        let row = ClosedAsk {
            id: ID.into(),
            question: "Which name should we ship?".into(),
            outcome: "answered".into(),
            answer: Some("Settings".into()),
            closed_at: 20_000,
            revision: Some(1),
            reopenable: Some(true),
            ..ClosedAsk::default()
        };
        let landed = ask_dialog::open_closed(s, By::Itself(second), &agent, &row).unwrap();
        assert_eq!(landed, crate::dialog::one_holder::Landed::There(first));
    });
    assert!(resume.send(()).is_ok());
    w.until("the original dialog now shows the open question", |rt| {
        rect_of(rt, "ask-previous").is_some()
    });
    expect_write(&w, &recorder, REOPEN, json!({"id":ID,"revision":1}));
}

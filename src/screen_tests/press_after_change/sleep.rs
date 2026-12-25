//! A person's sleep claim means sending a message wakes the Alfonso first.

use super::*;
use alfonso_core::model::{DndLayer, HoldClaim};
use alfonso_core::panes::chat_files::send_operation;
use alfonso_core::wire::dnd::{Done, Failure};
use alfonso_core::wire::{Link, Op};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Sender as Reply;

const WORDS: &str = "Is the release ready?";
type Wake = (Op, Value, Reply<Result<Done, Failure>>);
type Wakes = Rc<RefCell<Vec<Wake>>>;

fn set_claim(s: &mut App, agent: &str, claim: Option<&str>) {
    let layers: Vec<_> = claim
        .into_iter()
        .map(|claim| DndLayer {
            layer: "move_hold".into(),
            until_ms: None,
            held_by: vec![HoldClaim {
                claim: claim.into(),
                until_ms: None,
            }],
        })
        .collect();
    s.data.residences.rows.get_mut(agent).unwrap().dnd_layers = layers.clone();
    s.model
        .agents
        .iter_mut()
        .find(|row| row.id == agent)
        .unwrap()
        .dnd = layers;
}

fn record_wakes(s: &mut App, wakes: Wakes) {
    *s.data.link = Link::Connected {
        modules: 2,
        ready: 2,
    };
    s.data.dnd_wake_calls = Some(Box::new(move |op, params, reply| {
        wakes.borrow_mut().push((op, params, reply));
    }));
}

fn sleeping(claim: &str) -> (Runtime<App>, String, Wakes) {
    let wakes = Wakes::default();
    let (mut rt, agent) = chat_window(false, |s, agent| {
        s.chat_draft(crate::state::FIRST, agent).insert(WORDS);
        record_wakes(s, wakes.clone());
    });
    rt.update(|s, _| {
        *s.windows.first_mut().rail_open = true;
        set_claim(s, &agent, Some(claim));
    });
    settle(&mut rt, 3);
    assert!(
        rt.state.agent(&agent).and_then(|row| row.sleep()).is_some(),
        "the test fleet shows a sleep"
    );
    crate::gate::take_authorized();
    (rt, agent, wakes)
}

fn send(rt: &mut Runtime<App>) {
    let control = rect_of(rt, "send").expect("Send is drawn");
    click(rt, control);
}

fn answer(wakes: &Wakes, agent: &str, result: Result<Done, Failure>) {
    let calls = wakes.borrow();
    assert_eq!(calls.len(), 1, "one press issues one clear");
    let (op, params, reply) = &calls[0];
    assert_eq!(
        (*op, params),
        (
            Op::CoreDndClear,
            &json!({"scope":{"agent_id":agent,"kind":"agent_move"}})
        )
    );
    reply.send(result).unwrap();
}

fn success() -> Done {
    Done::SleepChanged {
        held: false,
        held_by: vec![],
    }
}

#[test]
fn chat_sleep_restart_only_sends_without_touching_the_sleep_claim() {
    let (mut rt, _, wakes) = sleeping("restart");
    send(&mut rt);
    assert!(
        wakes.borrow().is_empty(),
        "the send cleared a restart-only hold"
    );
    assert_eq!(sends(&rt), 1);
    assert_eq!(
        crate::gate::take_authorized(),
        [send_operation(FIRST.1, WORDS, &[])]
    );
}

#[test]
fn chat_sleep_send_clears_first_and_sends_once_when_the_clear_answers() {
    let (mut rt, agent, wakes) = sleeping("person");
    send(&mut rt);
    assert_eq!(sends(&rt), 0, "the message went before the wake answered");
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation {
            kind: "dnd.clear+session.enqueue_user_message",
            target: FIRST.1.into(),
            choice: json!([agent, WORDS]).to_string(),
        }]
    );
    answer(&wakes, &agent, Ok(success()));
    settle(&mut rt, 2);
    assert_eq!(sends(&rt), 1);
    assert_eq!(rt.state.chat_sends.as_ref().unwrap()[0].text, WORDS);
    rt.frame(4.);
    assert_eq!(sends(&rt), 1);
    assert_eq!(crate::gate::take_authorized(), []);
}

#[test]
fn chat_sleep_sends_at_the_three_second_cap_and_marks_the_unanswered_wake() {
    let (mut rt, agent, wakes) = sleeping("person");
    send(&mut rt);
    assert_eq!(wakes.borrow().len(), 1);
    rt.frame(2.95);
    assert_eq!(
        sends(&rt),
        0,
        "the message went before the clear's deadline"
    );
    rt.frame(0.05);
    assert_eq!(
        sends(&rt),
        1,
        "the message did not go out at the three-second deadline"
    );
    let row = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(&format!("rail-{agent}")))
        .unwrap();
    assert!(
        row.help
            .unwrap()
            .contains("may still be asleep. Look at it in the list.")
    );
    assert!(top_of(&rt, "Still asleep").is_some());
    assert!(
        wakes.borrow()[0].2.send(Ok(success())).is_err(),
        "late answers are no longer awaited"
    );
    rt.frame(4.);
    assert_eq!(sends(&rt), 1);
    assert_eq!(wakes.borrow().len(), 1);
}

#[test]
fn chat_sleep_a_press_that_showed_awake_cannot_authorize_a_wake() {
    let wakes = Wakes::default();
    let (mut rt, agent) = chat_window(false, |s, agent| {
        s.chat_draft(crate::state::FIRST, agent).insert(WORDS);
        record_wakes(s, wakes.clone());
    });
    assert!(rect_of(&rt, "chat-sleep-note").is_none());
    crate::gate::take_authorized();
    rt.update(|s, tx| {
        let at = crate::gate::now(s);
        let old = send_operation(FIRST.1, WORDS, &[]);
        s.windows
            .get_mut(tx.window_key())
            .gate
            .authorize(old, alfonso_core::gate::Press::Direct, at)
            .unwrap();
        set_claim(s, &agent, Some("person"));
        assert!(!s.chat_send(&agent, true, "send", "chat-2", false, tx));
    });
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(sends(&rt), 0);
    assert!(wakes.borrow().is_empty());
    assert_eq!(rt.state.composer(&agent).unwrap().draft.message(), WORDS);
}

#[test]
fn chat_sleep_a_look_only_window_can_neither_wake_nor_send() {
    let (mut rt, _, wakes) = sleeping("person");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    send(&mut rt);
    assert!(wakes.borrow().is_empty());
    assert_eq!(sends(&rt), 0);
    assert_eq!(crate::gate::take_authorized(), []);
}

#[test]
fn chat_sleep_sends_immediately_when_prefrontal_is_known_unreachable() {
    let (mut rt, _, wakes) = sleeping("person");
    rt.update(|s, _| *s.data.link = Link::Unavailable("link down".into()));
    send(&mut rt);
    assert!(wakes.borrow().is_empty());
    assert_eq!(sends(&rt), 1);
    assert!(top_of(&rt, "Still asleep").is_some());
}

#[test]
fn chat_sleep_refused_clear_still_sends_and_marks_the_row() {
    let (mut rt, agent, wakes) = sleeping("person");
    send(&mut rt);
    answer(&wakes, &agent, Err(Failure::OperatorRequired));
    settle(&mut rt, 2);
    assert_eq!(sends(&rt), 1);
    assert!(top_of(&rt, "Still asleep").is_some());
    rt.update(|s, _| set_claim(s, &agent, Some("restart")));
    rt.update(|s, _| s.data.apply_residences(alfonso_core::wire::residence::Update::Notice(
        alfonso_core::wire::residence::notice_for_tests(json!({"kind":"resync","cursor":"test:1","final":true,"agents":[{
            "agentId":agent,"activity":"idle","dnd_layers":[{"layer":"move_hold","held_by":[{"claim":"restart"}]}],
            "residence":{"harness":FIRST.0,"session":FIRST.1,"state":"active"},
        }]}).to_string().as_bytes()),
    )));
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Still asleep").is_none());
}

#[test]
fn chat_sleep_note_is_read_with_the_field_and_does_not_move_the_box() {
    let (mut rt, agent, _) = sleeping("restart");
    let bounds = |rt: &Runtime<App>| {
        [
            rect_of(rt, "prompt-2").unwrap(),
            rect_of(rt, "send").unwrap(),
        ]
    };
    let before = bounds(&rt);
    assert!(rect_of(&rt, "chat-sleep-note").is_none());
    change_under(&mut rt, |s| set_claim(s, &agent, Some("person")));
    assert_eq!(bounds(&rt), before);
    let name = &rt.state.agent(&agent).unwrap().name;
    let words = format!("{name} is asleep. Sending a message wakes it.");
    let note = rect_of(&rt, "chat-sleep-note").expect("the person's sleep shows a note");
    assert!(note[1] + note[3] <= before[0][1] + 1.);
    assert!(top_of(&rt, &words).is_some());
    let field = crate::chat::composer::words_key(2, &agent);
    rt.update(|_, tx| tx.focus(field, false));
    settle(&mut rt, 2);
    assert!(rt.elements().iter().any(|e| {
        e.focused
            && e.label
                .as_deref()
                .is_some_and(|label| label.contains(&words))
    }));
    rt.update(|s, _| set_claim(s, &agent, None));
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "chat-sleep-note").is_none());
    assert_eq!(bounds(&rt), before);
}

#[test]
fn chat_sleep_try_again_clears_first_and_uses_the_same_message_id() {
    let wakes = Wakes::default();
    let (mut rt, agent) = chat_window(false, |s, agent| {
        sent(
            s,
            agent,
            "c-failed",
            SendState::Unknown("no answer came back".into()),
        );
        record_wakes(s, wakes.clone());
    });
    rt.update(|s, _| set_claim(s, &agent, Some("person")));
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    let retry = rect_of(&rt, "sent-retry-c-failed").expect("Try again is offered");
    click(&mut rt, retry);
    assert_eq!(sends(&rt), 0);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].kind, "dnd.clear+session.enqueue_user_message");
    answer(&wakes, &agent, Ok(success()));
    settle(&mut rt, 2);
    let messages = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].id, "c-failed");
}

#[test]
fn chat_sleep_send_now_clears_first_and_then_promotes() {
    let wakes = Wakes::default();
    let (mut rt, agent) = chat_window(true, |s, agent| {
        sent(s, agent, "c-first", SendState::Taken);
        sent(s, agent, "c-second", SendState::Taken);
        record_wakes(s, wakes.clone());
    });
    rt.update(|s, _| set_claim(s, &agent, Some("person")));
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    let control = rect_of(&rt, "sent-send-now-c-second").expect("Send now is offered");
    click(&mut rt, control);
    let operation = Operation {
        kind: "dnd.clear+session.promote_send",
        target: FIRST.1.into(),
        choice: json!([agent, "c-second"]).to_string(),
    };
    assert_eq!(promotions(&rt), []);
    assert_eq!(
        crate::gate::take_authorized(),
        std::slice::from_ref(&operation)
    );
    answer(&wakes, &agent, Ok(success()));
    settle(&mut rt, 2);
    assert_eq!(promotions(&rt), [operation]);
    assert_eq!(
        sends(&rt),
        0,
        "Send now promotes rather than enqueuing a second message"
    );
}

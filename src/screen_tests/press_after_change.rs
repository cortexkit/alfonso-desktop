//! A press on a chat's control after the data under it changed acts on what
//! the chat shows after the change. Rune keeps a pane whose cells did not
//! change without building it again, so the handlers of a kept pane live
//! across frames; each test here first brings the window to rest, then lands
//! a change the way the live app does, checks that the change built the
//! chat's pane or the row it is about again, and only then presses.

use super::*;

use alfonso_core::gate::Operation;
use alfonso_core::wire::outbox::{Delivery, SendState, Sent};
use serde_json::json;

use super::pane_cells::{after_change, assert_kept};

mod sleep;

/// The session the chat follows at first, and the one a fleet notice moves
/// it to.
const FIRST: (&str, &str) = ("broca", "ses_head");
const MOVED: (&str, &str) = ("broca", "ses_moved");

/// A fleet row for `agent` living in `session`, as the fleet watch delivers
/// one.
fn lives_in(s: &mut App, agent: &str, (harness, session): (&str, &str), activity: &str) {
    let row = serde_json::from_value(serde_json::json!({
        "agentId": agent, "activity": activity,
        "residence": { "harness": harness, "session": session, "state": "active" }
    }))
    .unwrap();
    s.data.residences.rows.insert(agent.to_string(), row);
}

const PAGE: &[u8] = include_bytes!("../../fixtures/phone-reader-send-held-v1/06-page-taken.json");

/// The person's messages that the recorded chat lists as waiting for their turn.
fn waiting() -> Vec<alfonso_core::wire::transcript::QueuedSend> {
    let mut page = crate::chat::scenes::reply(PAGE);
    serde_json::from_value(page["queuedSends"].take()).expect("the page lists messages")
}

/// A chat on its own in the window, following `FIRST` with a turn running
/// when `busy`, with every send and promotion recorded instead of going
/// out, and the input gate letting a press through. Both sessions are
/// readable, as the app holds them once it has followed them.
fn chat_window(busy: bool, setup: impl FnOnce(&mut App, &str)) -> (Runtime<App>, String) {
    let mut rt = window_of((1100., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, tx| {
        s.show_alone(agent.clone());
        lives_in(s, &agent, FIRST, if busy { "busy" } else { "idle" });
        for (harness, session) in [FIRST, MOVED] {
            let key = (harness.to_string(), session.to_string());
            s.data.hold_chat_page(&key, &json!({"messages": []}));
        }
        let key = (FIRST.0.to_string(), FIRST.1.to_string());
        let mut page = crate::chat::scenes::reply(PAGE);
        page["sender"] = json!({"modes": ["steer"], "promote": true});
        if busy {
            page["activity"] = "busy".into();
        }
        s.data.hold_chat_page(&key, &page);
        s.data.chat_waits(&key, &waiting());
        s.chat_sends = Some(Vec::new());
        s.chat_promotions = Some(Vec::new());
        setup(s, &agent);
        tx.focus(crate::holder::pane_key(2), false);
    });
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    settle(&mut rt, 3);
    (rt, agent)
}

/// A message this app sent to `agent`'s chat, standing as `state`.
fn sent(s: &mut App, agent: &str, id: &str, state: SendState) {
    let mut sent = Sent::for_test("Waiting for the running turn", state);
    sent.id = id.to_string();
    sent.agent = agent.to_string();
    (sent.harness, sent.session) = (FIRST.0.to_string(), FIRST.1.to_string());
    sent.at = s.model.now + s.data.outbox.sent.len() as i64;
    s.data.outbox.sent.push(sent);
}

/// The answer to message `id`'s send landing as `state`.
fn delivered(s: &mut App, id: &str, state: SendState) {
    s.data.outbox.apply_delivery(
        id,
        Delivery {
            state,
            refusal: None,
            uploads: Vec::new(),
            id: id.to_string(),
            wait: None,
            renew: false,
            holder_changed: false,
            unreachable: false,
            for_now: None,
        },
    );
}

/// Brings the window to rest, lands `change`, and checks that the frame
/// after it built the chat's pane again. Drops what the gate passed until
/// then.
fn change_under(rt: &mut Runtime<App>, change: impl FnOnce(&mut App)) {
    assert_kept(rt);
    let built = after_change(rt, change);
    assert!(
        built.contains(&2),
        "the change did not build the chat's pane again: {built:?}"
    );
    crate::gate::take_authorized();
}

fn sends(rt: &Runtime<App>) -> usize {
    rt.state.chat_sends.as_ref().unwrap().len()
}

fn promotions(rt: &Runtime<App>) -> Vec<Operation> {
    rt.state
        .chat_promotions
        .as_ref()
        .unwrap()
        .iter()
        .map(|(operation, _)| operation.clone())
        .collect()
}

#[test]
fn send_after_the_chat_moved_to_another_session_sends_to_the_session_shown() {
    let (mut rt, agent) = chat_window(false, |s, agent| {
        s.chat_draft(crate::state::FIRST, agent)
            .insert("Is the release ready?");
    });
    let send = rect_of(&rt, "send").expect("the way to send is drawn");
    let id = agent.clone();
    change_under(&mut rt, |s| lives_in(s, &id, MOVED, "idle"));
    click(&mut rt, send);
    let operation =
        alfonso_core::panes::chat_files::send_operation(MOVED.1, "Is the release ready?", &[]);
    assert_eq!(
        rt.state.chat_send_operations,
        std::slice::from_ref(&operation)
    );
    assert_eq!(crate::gate::take_authorized(), [operation]);
    let out = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(
        out[0].session, MOVED.1,
        "the message went to the session shown"
    );
}

#[test]
fn moving_send_waits_visibly_and_is_taken_once_without_another_press() {
    use subc_client_rs::CallError;

    fn wait_for(rt: &mut Runtime<App>, check: impl Fn(&Runtime<App>) -> bool) {
        for _ in 0..60 {
            rt.frame(1. / 60.);
            if check(rt) {
                return;
            }
        }
        assert!(check(rt), "the chat did not reach the expected state");
    }

    let (mut rt, agent) = chat_window(false, |s, agent| {
        s.chat_draft(crate::state::FIRST, agent)
            .insert("Is the release ready?");
    });
    let send = rect_of(&rt, "send").expect("the way to send is drawn");
    crate::gate::take_authorized();
    click(&mut rt, send);
    wait_for(&mut rt, |rt| sends(rt) == 1);
    let first = rt.state.chat_sends.as_ref().unwrap()[0].clone();
    let refused = serde_json::from_slice(include_bytes!(
        "../../fixtures/phone-reader-send-moved-v1/01-send-moving.json"
    ))
    .unwrap();
    let line = format!(
        "{} is moving. Your message goes out once the move is done.",
        rt.state.agent(&agent).unwrap().name
    );
    rt.update(|s, _| {
        s.data.outbox.apply_delivery(
            &first.id,
            first.recorded_delivery(Err(CallError::Module(refused))),
        );
    });
    wait_for(&mut rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(&line))
    });
    assert!(rect_of(&rt, &format!("sent-edit-{}", first.id)).is_some());
    assert!(rect_of(&rt, &format!("sent-delete-{}", first.id)).is_some());
    assert!(rect_of(&rt, &format!("sent-retry-{}", first.id)).is_none());

    // The local reader names the new chat before the five-second wake.
    rt.update(|s, _| lives_in(s, &agent, MOVED, "idle"));
    wait_for(&mut rt, |rt| sends(rt) == 2);
    let second = rt.state.chat_sends.as_ref().unwrap()[1].clone();
    assert_eq!(second.id, first.id);
    assert_eq!(second.session, MOVED.1);
    rt.update(|s, _| {
        s.data.outbox.apply_delivery(
            &second.id,
            second.recorded_delivery(Ok(br#"{"result":{"ok":true}}"#.to_vec())),
        );
    });
    wait_for(&mut rt, |rt| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.text
                    .as_deref()
                    .is_some_and(|text| text.starts_with("Sent · "))
        })
    });
    rt.frame(6.);
    assert_eq!(sends(&rt), 2, "the taken send was tried again");
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "only the original press authorized a send"
    );
}

#[test]
fn stop_held_after_the_turn_under_it_left_sends_nothing() {
    let (mut rt, agent, _) = running_composer();
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let stop = composer_stop(&rt);
    let id = agent.clone();
    change_under(&mut rt, |s| lives_in(s, &id, MOVED, "idle"));
    assert!(rect_of(&rt, "stop").is_none(), "Stop is still drawn");
    press_and_hold(&mut rt, stop);
    pass(&mut rt, 3.3);
    let_go(&mut rt, stop);
    assert_eq!(rt.state.chat_stop_operations, []);
    assert_eq!(crate::gate::take_authorized(), []);
}

#[test]
fn try_again_after_the_answer_left_it_unconfirmed_sends_nothing() {
    let (mut rt, _) = chat_window(true, |s, agent| {
        sent(
            s,
            agent,
            "c-failed",
            SendState::Unknown("no answer came back".into()),
        );
    });
    let retry = rect_of(&rt, "sent-retry-c-failed").expect("Try again is offered");
    change_under(&mut rt, |s| {
        delivered(s, "c-failed", SendState::Unconfirmed)
    });
    assert!(rect_of(&rt, "sent-retry-c-failed").is_none());
    click(&mut rt, retry);
    assert_eq!(
        sends(&rt),
        0,
        "a message the chat no longer offers to send went"
    );
    assert_eq!(crate::gate::take_authorized(), []);
}

#[test]
fn send_now_after_the_newest_was_answered_promotes_the_message_shown() {
    let (mut rt, _) = chat_window(true, |s, agent| {
        sent(s, agent, "c-first", SendState::Taken);
        sent(s, agent, "c-second", SendState::Taken);
    });
    let second = rect_of(&rt, "sent-send-now-c-second").expect("the newest offers Send now");
    // The chat's list says whether a message still waits, whatever the answer to
    // its send was: here the runner takes the second one into the turn. The pane
    // stays as it is and draws only that row again, which has no button then.
    assert_kept(&mut rt);
    after_change(&mut rt, |s| {
        let key = (FIRST.0.to_string(), FIRST.1.to_string());
        let first: Vec<_> = waiting()
            .into_iter()
            .filter(|send| send.client_message_id != "c-second")
            .collect();
        assert_eq!(first.len(), 1);
        s.data.chat_waits(&key, &first);
    });
    crate::gate::take_authorized();
    assert!(rect_of(&rt, "sent-send-now-c-second").is_none());
    click(&mut rt, second);
    assert_eq!(promotions(&rt), [], "a press where Send now stood promoted");
    assert_eq!(crate::gate::take_authorized(), []);
    rt.frame(1.);
    let first = rect_of(&rt, "sent-send-now-c-first").expect("the newest waiting offers Send now");
    click(&mut rt, first);
    let operation = Operation {
        kind: "session.promote_send",
        target: FIRST.1.to_string(),
        choice: "c-first".to_string(),
    };
    assert_eq!(promotions(&rt), std::slice::from_ref(&operation));
    assert_eq!(crate::gate::take_authorized(), [operation]);
}

#[test]
fn delete_after_the_answer_took_the_message_puts_nothing_away() {
    let (mut rt, _) = chat_window(true, |s, agent| {
        sent(s, agent, "c-moving", SendState::Moving);
    });
    let delete = rect_of(&rt, "sent-delete-c-moving").expect("Delete is offered");
    change_under(&mut rt, |s| delivered(s, "c-moving", SendState::Held));
    assert!(rect_of(&rt, "sent-delete-c-moving").is_none());
    click(&mut rt, delete);
    assert!(
        rt.state.data.outbox.get("c-moving").is_some(),
        "a press where Delete stood put the message away"
    );
    assert_eq!(sends(&rt), 0);
    assert_eq!(crate::gate::take_authorized(), []);
}

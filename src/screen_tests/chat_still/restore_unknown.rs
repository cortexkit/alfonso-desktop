use super::{
    listed::{Played, Plays},
    refused_reset::{nothing_sent, opened},
    *,
};
use crate::screen_tests::menus::{labels, secondary};
use alfonso_core::wire::outbox::{SendState, new_sent};
use subc_client_rs::CallError;

const RECORDING: &str =
    include_str!("../../../fixtures/chat-restore-unknown/thal-restore-ee2fbfe6.json");
const AT: i64 = 1_767_225_600_000;
const WORDS: &str = "words";
const LINE: &str = "May not have arrived";

fn recording() -> Value {
    let all: Value = serde_json::from_str(RECORDING).unwrap();
    all["restore"]["fonso"].clone()
}

fn empty_chat() -> Played {
    opened(&json!({"log":"restore-chat","asOf":1,"view":"full","stretches":[{}],"entries":[]}))
}

fn remember_send(played: &mut Played, id: &str, state: SendState) {
    let mut sent = new_sent(
        &played.agent,
        &played.chat,
        WORDS.into(),
        vec![],
        AT,
        false,
        None,
    );
    sent.id = id.into();
    sent.state = state;
    played.rt.update(|s, _| s.data.outbox.enqueue(sent));
}

fn direct(played: &mut Played, id: &str, answer: &Value) {
    let error = CallError::Module(serde_json::from_value(answer.clone()).unwrap());
    played.rt.update(|s, _| {
        let sent = s.data.outbox.get(id).unwrap();
        s.data
            .outbox
            .apply_delivery_at(id, sent.recorded_delivery(Err(error)), AT);
    });
}

fn listed(played: &mut Played, answer: &Value) {
    let notice = serde_json::from_value(json!({
        "log":"restore-chat", "after":1, "asOf":2, "view":"full", "entries":answer["entries"],
    }))
    .unwrap();
    played.hears(&notice);
}

fn shown(rt: &Runtime<App>, words: &str) -> Vec<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .collect()
}

#[track_caller]
fn no_resend(played: &Played, case: &str) {
    nothing_sent(played);
    for forbidden in ["Send again", "Try now", "Edit"] {
        assert!(
            shown(&played.rt, forbidden).is_empty(),
            "{case}: offered {forbidden}"
        );
    }
}

#[track_caller]
fn check_row(played: &mut Played, id: &str, local: bool, case: &str) {
    for _ in 0..60 {
        tick(&mut played.rt);
        let settled = !local
            || played
                .rt
                .state
                .data
                .outbox
                .get(id)
                .is_some_and(|sent| sent.state == SendState::Unconfirmed);
        if settled && shown(&played.rt, LINE).len() == 1 {
            break;
        }
    }
    no_resend(played, case);
    let rt = &mut played.rt;
    assert_eq!(shown(rt, LINE).len(), 1, "{case}: status");
    let visible = shown(rt, WORDS);
    assert_eq!(visible.len(), 1, "{case}: message");
    assert_eq!(
        rt.state.data.outbox.get(id).map(|sent| sent.state),
        local.then_some(SendState::Unconfirmed),
        "{case}: this device's outbox"
    );

    // Send controls are under the bubble; its menu has the text commands.
    let controls: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "button")
        .filter_map(|e| e.key)
        .filter(|key| key.starts_with("sent-"))
        .collect();
    let delete = format!("sent-delete-{id}");
    assert!(
        controls.is_empty() || controls.as_slice() == std::slice::from_ref(&delete),
        "{case}: unexpected controls {controls:?}"
    );
    if local {
        assert_eq!(controls, [delete], "{case}: no Delete button");
    }
    secondary(rt, visible[0].rect);
    let menu = labels(rt);
    assert!(
        menu.iter().any(|label| label == "Copy message"),
        "{case}: {menu:?}"
    );
    assert!(
        menu.iter()
            .all(|label| matches!(label.as_str(), "Copy message" | "Quote message")),
        "{case}: {menu:?}"
    );
    eprintln!("{case}: {LINE}; send controls {controls:?}; menu {menu:?}");
    press_key(rt, Key::Escape);
    nothing_sent(played);
}

#[test]
fn direct_refusal_without_a_chat_entry_cannot_be_sent_again() {
    let mut played = empty_chat();
    remember_send(&mut played, "direct", SendState::Sending);
    direct(&mut played, "direct", &recording()["direct"]);
    check_row(&mut played, "direct", true, "restore/fonso/direct");
}

fn check_listed(form: &str, state: SendState) {
    let recording = recording();
    for (device, local) in [("this device", true), ("other device", false)] {
        let mut played = empty_chat();
        if local {
            remember_send(&mut played, form, state.clone());
        }
        listed(&mut played, &recording[form]);
        check_row(
            &mut played,
            form,
            local,
            &format!("restore/fonso/{form} ({device})"),
        );
    }
}

#[test]
fn queued_entry_cannot_be_sent_again_on_either_device() {
    check_listed("queued", SendState::Taken);
}

#[test]
fn held_entry_cannot_be_sent_again_on_either_device() {
    check_listed("held", SendState::Held);
}

#[test]
fn direct_refusal_and_chat_entry_show_one_message_in_either_order() {
    let recording = recording();
    for form in ["queued", "held"] {
        for direct_first in [true, false] {
            let case = format!("restore/fonso/{form} (direct first: {direct_first})");
            let mut played = empty_chat();
            remember_send(&mut played, form, SendState::Sending);
            if direct_first {
                direct(&mut played, form, &recording["direct"]);
                check_row(&mut played, form, true, &format!("{case}, before entry"));
            }
            listed(&mut played, &recording[form]);
            assert!(
                played
                    .rt
                    .state
                    .data
                    .held_chat_list(&played.chat)
                    .unwrap()
                    .held()
                    .entry(form)
                    .is_some(),
                "{case}: chat entry is held"
            );
            if !direct_first {
                // The in-flight request can still own the local status until it answers.
                tick(&mut played.rt);
                no_resend(&played, &case);
                direct(&mut played, form, &recording["direct"]);
            }
            check_row(&mut played, form, true, &case);
        }
    }
}

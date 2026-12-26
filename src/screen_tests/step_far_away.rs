//! A step can be opened that the app doesn't hold yet: a link names one from
//! long ago, or Back goes to it. The dialog opens at once and looks for it in
//! the whole chat.

use alfonso_chat::list::sample::Sample;
use rune::Key;
use serde_json::{Value, json};

use super::{
    paired_reads::{drawn, window_with_recorder},
    press_key, rect_of,
};
use crate::{panes::step_log, views::Component};

/// Replies with these numbers, as a page of a chat that goes on above.
fn page(from: u64, to: u64) -> Value {
    let row = |at: u64| {
        json!({
            "messageId": format!("m{at}"), "ordinal": at, "role": "assistant",
            "parts": [{"type": "text", "text": format!("Reply {at}")}],
        })
    };
    let rows: Vec<Value> = (from..=to).map(row).collect();
    json!({"nextBeforeOrdinal": from, "messages": rows})
}

#[test]
fn a_step_that_isnt_held_is_looked_for_and_one_that_is_gone_says_so() {
    let end = json!(Sample::of_page(&page(201, 300)).opening());
    let answer = |mut more: Value| {
        for name in ["log", "asOf", "view"] {
            more[name] = end[name].clone();
        }
        serde_json::to_vec(&more).unwrap()
    };
    let mut around = json!(Sample::of_page(&page(40, 60)).opening());
    around["stretches"] = json!([{"from": "0000000040", "before": "0000000061"}]);
    let entries = around["entries"].as_array_mut().unwrap();
    entries.retain(|entry| entry["kind"] != "chat");
    assert_eq!(entries.len(), 21);
    let mut w = window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::StepLog);
        let read = "session.chat_read";
        here.events(
            "session.chat_watch",
            vec![serde_json::to_vec(&end).unwrap()],
        )
        .reply_when(read, json!({"around": "m50"}), answer(around))
        .reply_when(
            read,
            json!({"around": "gone"}),
            answer(json!({"neverSeen": ["gone"]})),
        );
    });
    let newest = step_log::head_key(2, "m300");
    w.until("the log at its end", |rt| rect_of(rt, &newest).is_some());
    let stands = rect_of(&w.rt, &newest);
    let chat = ("broca".to_owned(), w.agent.clone());
    let open = |w: &mut super::paired_reads::Paired, step: &str| {
        let (chat, step) = (chat.clone(), step.to_owned());
        w.rt.update(|s, tx| crate::dialog::step::open(s, 2, chat, step, "Clio".into(), tx));
        w.rt.frame(0.);
    };

    open(&mut w, "m50");
    assert!(rect_of(&w.rt, "step-dialog").is_some(), "it opens at once");
    assert!(drawn(&w.rt, "Reading…"));
    w.until("the step's own row in the list", |rt| {
        rect_of(rt, "step-dialog-row-m50").is_some()
    });
    for beside in ["m49", "m51"] {
        assert!(rect_of(&w.rt, &format!("step-dialog-row-{beside}")).is_some());
    }
    assert!(!drawn(&w.rt, "Reading…"));
    press_key(&mut w.rt, Key::Up);
    let picked = |w: &super::paired_reads::Paired| match w.rt.state.place().dialogs.last() {
        Some(alfonso_core::history::Shown::Step(step)) => Some(step.pick.clone()),
        _ => None,
    };
    assert_eq!(picked(&w).as_deref(), Some("m49"));
    press_key(&mut w.rt, Key::Escape);
    assert_eq!(rect_of(&w.rt, &newest), stands, "the log itself stays");

    open(&mut w, "gone");
    w.until("the words for a step that is gone", |rt| {
        drawn(rt, alfonso_core::step_log::STEP_GONE)
    });
    assert!(!drawn(&w.rt, "Reading…"));
}

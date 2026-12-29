//! A pane whose Chat tab was turned to one that reads the same chat and draws no
//! rows of it. How the chat stands is asked for all the same, by a dialog or a
//! menu, and has to be what the chat says now.

use alfonso_core::wire::transcript::Key as ChatKey;
use rune::Runtime;
use serde_json::json;

use super::paired_reads::{Paired, window_with_recorder};
use crate::state::{App, FIRST};
use crate::views::{Component, Node};

const PAGE: &str = "session.transcript_page";
const STOP: &str = "session.stop_all";
const PANE: u64 = 2;

/// The focused Fonso's chat in a pane with three tabs, while its run `run-1` goes
/// on.
fn window() -> (Paired, ChatKey) {
    let mut w = window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.set_shown_root(Node::Group {
            id: 1,
            agent: agent.to_owned(),
            root: Box::new(Node::Pane {
                id: PANE,
                component: Component::Chat,
                tabs: vec![Component::Chat, Component::StepLog, Component::ContextMap],
                chat_detail: None,
            }),
        });
        s.chats.remove(agent);
        let call = |key: &str| {
            json!({"type": "tool", "tool": "read", "callKey": key, "callId": key,
                "status": "completed", "arguments": "{\"filePath\":\"/notes.md\"}",
                "content": "Some notes."})
        };
        let page = json!({"result": {"version": "history:1", "activity": "busy",
        "lastRun": {"runId": "run-1", "state": "active"},
        "sender": {"interrupt": true, "stopAll": true, "modes": ["steer"]},
        "model": {"provider": "anthropic", "model": "the-first"},
        "messages": [
            {"messageId": "m1", "ordinal": 1, "role": "user",
                "parts": [{"type": "text", "text": "Read the notes, please."}]},
            {"messageId": "m2", "ordinal": 2, "role": "assistant",
                "parts": [call("one"), call("two")]},
        ]}});
        here.reply(PAGE, page.to_string());
        here.reply(
            STOP,
            include_str!("../../fixtures/phone-reader-stop-all-v1/01-full.json"),
        );
    });
    let key = w.rt.state.data.chat_of(&w.agent).unwrap();
    w.until("the running chat", |rt| {
        rt.state.data.chat_stoppable(&key).as_deref() == Some("run-1")
    });
    (w, key)
}

fn turn(w: &mut Paired, tab: Component) {
    w.rt.update(|s, _| assert!(s.show_tab(FIRST, PANE, tab), "{tab:?} is one of its tabs"));
    w.idle();
}

/// The run that was on ends, and another begins, with another model.
fn another_run_begins(w: &mut Paired, key: &ChatKey) {
    w.here.chat_goes_on(&key.1, |chat| {
        chat.stands(json!({"activity": {"state": "idle"},
            "lastRun": {"runId": "run-1", "state": "completed"}}))
    });
    w.here.chat_goes_on(&key.1, |chat| {
        chat.stands(json!({"activity": {"state": "busy"},
            "lastRun": {"runId": "run-2", "state": "active"},
            "model": {"provider": "anthropic", "model": "the-second"}}))
    });
    w.until("the second run in the list", |rt| {
        let list = rt.state.data.held_chat_list(key).unwrap();
        let chat = list.held().chat().unwrap();
        chat.content["lastRun"]["runId"] == "run-2"
    });
}

#[test]
fn stop_everything_names_the_run_that_goes_on_when_the_chats_tab_was_turned() {
    for tab in [Component::StepLog, Component::ContextMap] {
        let (mut w, key) = window();
        turn(&mut w, tab);
        another_run_begins(&mut w, &key);
        let agent = w.agent.clone();
        let (_, model) = w.rt.state.data.chat_model_inputs(&agent);
        let model = model.map(|model| model.model);
        assert_eq!(model.as_deref(), Some("the-second"), "behind {tab:?}");
        w.rt.update(|s, tx| {
            let by = crate::dialog::one_holder::By::Press(tx);
            crate::dialog::stop_everything::open(s, by, &agent);
        });
        // As when the button was held to its end.
        w.rt.update(|s, _| {
            crate::dialog::stop_everything::aim(s, FIRST).expect("a stop to hold for");
            crate::dialog::stop_everything::send(s, FIRST);
        });
        let here = w.here.clone();
        w.until("the stop", |_| {
            here.asked().iter().any(|asked| asked.method == STOP)
        });
        let asked = w.here.asked();
        let stops: Vec<_> = asked.iter().filter(|asked| asked.method == STOP).collect();
        assert_eq!(stops.len(), 1);
        assert_eq!(stops[0].params["runId"], "run-2", "behind {tab:?}");
    }
}

#[test]
fn a_chat_whose_tab_comes_back_has_no_ring_from_before() {
    let ringed = |rt: &Runtime<App>, agent: &str| {
        let reader = rt.state.chat_reader(FIRST, PANE, agent).unwrap();
        reader.ringed().map(str::to_owned)
    };
    for tab in [Component::StepLog, Component::ContextMap] {
        let (mut w, _) = window();
        let agent = w.agent.clone();
        let reader = w.rt.state.chat_reader(FIRST, PANE, &agent).unwrap();
        let stop = reader.last_stop(|_| true).expect("a control").to_owned();
        w.rt.update(|s, _| s.pick_chat_ring(FIRST, PANE, &agent, Some(stop.clone())));
        w.idle();
        assert_eq!(ringed(&w.rt, &agent), Some(stop), "it stays by itself");
        turn(&mut w, tab);
        turn(&mut w, Component::Chat);
        assert_eq!(ringed(&w.rt, &agent), None, "after {tab:?}");
    }
}

//! What of a pane stays while nobody looks at it.

use super::*;
use crate::chat::served::{Served, page};
use alfonso_core::views::{Component, Node};
use serde_json::{Value, json};

fn rows(from: u64, through: u64) -> Vec<Value> {
    (from..=through)
        .map(|at| {
            let mut parts = vec![json!({"type":"text", "text":format!("Message {at}")})];
            if matches!(at, 1 | 399 | 401) {
                parts.push(json!({"type":"tool", "tool":"read", "status":"completed"}));
            }
            let role = if at % 2 == 0 { "user" } else { "assistant" };
            json!({"messageId":format!("m{at}"), "ordinal":at, "role":role, "parts":parts})
        })
        .collect()
}

fn fixture() -> (Runtime<App>, String) {
    let mut rt = window_of((1200., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let key = ("broca".into(), "retained-chat".into());
    rt.update(|s, _| {
        s.show_alone(agent.clone());
        s.model.source = alfonso_core::model::Source::Live;
        Served::new(s, &agent, &key, &page(&rows(1, 401)));
    });
    wait(&mut rt, "the chat at its end", |rt| {
        rt.scroll_at_bottom(&chat_area(&rt.state, 2)) == Some(true)
    });
    (rt, agent)
}

fn wait(rt: &mut Runtime<App>, expected: &str, found: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..30 {
        if found(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(found(rt), "did not reach {expected}");
}

fn away(rt: &mut Runtime<App>, scope: &str) {
    rt.update(|_, tx| tx.scroll_by(scope, 0., -400.));
    wait(rt, "viewport away from the end", |rt| {
        rt.scroll_at_bottom(scope) == Some(false)
    });
}

/// Every element of the chat in sight, by key, with its place.
fn chat_in_sight(rt: &Runtime<App>) -> Vec<(String, [f32; 4])> {
    let [_, top, _, height] = rect_of(rt, &chat_area(&rt.state, 2)).expect("the chat is drawn");
    let elements = rt.elements().into_iter();
    let rows = elements.filter(|element| {
        let row = element.path.split_once("/rows-2/");
        let is_row = row.is_some_and(|(_, row)| !row.contains('/'));
        let [_, y, _, h] = element.rect;
        is_row && !element.exiting && y + h > top && y < top + height
    });
    rows.map(|row| (row.key.unwrap_or_default(), row.rect))
        .collect()
}

/// The first frame of a chat somebody comes back to is the last one before they
/// left: its rows, its folds and where it was read. Only the ring, which is
/// where the keyboard was, goes.
#[test]
fn a_chat_is_found_as_it_was_left_but_for_the_ring() {
    let (mut rt, agent) = fixture();
    let first = crate::state::FIRST;
    let root = Node::Group {
        id: 1,
        agent: agent.clone(),
        root: Box::new(Node::pane(2, Component::Chat)),
    };
    rt.update(|s, _| {
        s.set_shown_root(root.clone());
        s.chat_pick(first, &agent, Level::Activity);
    });
    settle(&mut rt, 6);
    let reader = |rt: &Runtime<App>| rt.state.chat_reader(first, 2, &agent).map(|_| ());
    let id = {
        let reader = rt.state.chat_reader(first, 2, &agent).unwrap();
        let keys = reader.row_keys().into_iter();
        keys.filter(|key| reader.stretch_open(key).is_some())
            .last()
            .expect("the last call has a fold")
    };
    let was = rt.state.chat_reader(first, 2, &agent).unwrap();
    let was = was.stretch_open(&id).unwrap();
    rt.update(|s, _| s.chat_toggle_stretch(first, 2, &agent, &id));
    settle(&mut rt, 6);
    for scrolled_back in [false, true] {
        if scrolled_back {
            let area = chat_area(&rt.state, 2);
            away(&mut rt, &area);
        }
        settle(&mut rt, 6);
        let before = chat_in_sight(&rt);
        assert!(before.len() > 3, "{before:?}");
        rt.update(|s, _| s.pick_chat_ring(first, 2, &agent, Some(id.clone())));
        rt.update(|s, _| s.show_pane_alone(agent.clone(), Component::Board));
        settle(&mut rt, 6);
        assert!(rect_of(&rt, &chat_area(&rt.state, 2)).is_none());
        assert!(reader(&rt).is_some(), "the pane's reader is gone");
        rt.update(|s, _| s.set_shown_root(root.clone()));
        rt.frame(0.);
        assert_eq!(chat_in_sight(&rt), before, "scrolled back {scrolled_back}");
        let now = rt.state.chat_reader(first, 2, &agent).unwrap();
        assert_eq!(now.stretch_open(&id), Some(!was));
        assert_eq!(now.ringed(), None, "the ring must not be restored");
        settle(&mut rt, 6);
        assert_eq!(chat_in_sight(&rt), before, "it moved afterwards");
    }
}

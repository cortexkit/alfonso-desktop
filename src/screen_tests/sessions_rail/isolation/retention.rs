//! A Fonso's chat the person had scrolled back in when a session opened over
//! its page. Nothing is read for it meanwhile, and Back shows the same row, folds,
//! draft and pane. What a chat that nobody looks at keeps is the chat crate's to
//! say, and is tested there.

use alfonso_chat::list::sample::Sample;
use alfonso_core::chat_levels::Level;
use alfonso_core::model::Source;
use alfonso_core::wire::transcript::Key as ChatKey;
use rune::ElementInfo;
use serde_json::{Value, json};

use super::super::chat::back;
use super::*;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{chat_area, focus_message_box, press_text};
use crate::views::{Component, NodeView as _};

/// The Chat pane of a page that shows one Fonso's chat alone.
const PANE: u64 = 2;
/// The messages the chat holds.
const HELD: usize = 401;

fn rows() -> Vec<Value> {
    (1..=HELD)
        .map(|at| {
            let mut parts = vec![json!({"type": "text", "text": format!("Message {at}")})];
            if at == 399 {
                parts.push(json!({"type": "tool", "tool": "read", "status": "completed"}));
            }
            let role = if at % 2 == 0 { "user" } else { "assistant" };
            json!({
                "messageId": format!("m{at}"), "ordinal": at, "role": role, "parts": parts,
            })
        })
        .collect()
}

/// Holds [`HELD`] messages as the chat `key`, with older ones to read.
pub(super) fn hold(s: &mut App, key: &ChatKey) {
    let page = json!({"messages": rows(), "nextBeforeOrdinal": 1});
    s.data.hold_chat_list(key, &Sample::of_page(&page));
}

/// Shows the rail's first Fonso's chat alone on the page, its session `key`,
/// with the messages of [`hold`]. No connection reads the chat.
fn alone(s: &mut App, key: &ChatKey) -> String {
    let agent = crate::rail::order(&s.model, None)[0].id.clone();
    s.show_alone(agent.clone());
    s.model.source = Source::Live;
    let home = serde_json::from_value(json!({
        "agentId": agent, "activity": "idle", "pendingAskCount": 0,
        "residence": {"harness": key.0, "session": key.1, "state": "active"},
    }))
    .unwrap();
    s.data.residences.rows.insert(agent.clone(), home);
    s.data.call_dialog_calls = Some(Vec::new());
    hold(s, key);
    agent
}

fn key() -> ChatKey {
    ("broca".into(), "covered-chat".into())
}

/// The messages in sight, each with where its words stand.
fn in_sight(elements: Vec<ElementInfo>) -> Vec<(String, i32)> {
    elements
        .into_iter()
        .filter(|e| !e.exiting && e.visible[3] > 0.)
        .filter_map(|e| {
            let words = e.text.filter(|words| words.starts_with("Message "))?;
            Some((words, e.rect[1].round() as i32))
        })
        .collect()
}

#[track_caller]
fn wait(rt: &mut Runtime<App>, expected: &str, found: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if found(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(found(rt), "did not reach {expected}");
}

/// Scrolls the chat in `viewport` well up from its newest message.
fn scroll_back(rt: &mut Runtime<App>, viewport: &str) {
    wait(rt, "the chat at its newest message", |rt| {
        rt.scroll_at_bottom(viewport) == Some(true)
    });
    // Part of a row, so Back has a place inside one to return to.
    rt.update(|_, tx| tx.scroll_by(viewport.to_owned(), 0., -2987.));
    wait(rt, "the chat scrolled back", |rt| {
        rt.scroll_at_bottom(viewport) == Some(false)
    });
    settle(rt, 6);
}

#[test]
fn back_shows_a_chat_at_the_row_fold_draft_and_pane_it_was_left_with() {
    let key = key();
    let mut rt = window_of((1200., 900.));
    let mut agent = String::new();
    rt.update(|s, _| {
        agent = alone(s, &key);
        s.chat_pick(FIRST, &agent, Level::Activity);
    });
    settle(&mut rt, 6);
    let open = |rt: &Runtime<App>, id: &str| {
        let reader = rt.state.chat_reader(FIRST, PANE, &agent);
        reader.and_then(|reader| reader.stretch_open(id))
    };
    // The line of its only call, which is the message's second part.
    let fold = "run:m399#k1:call".to_owned();
    assert!(open(&rt, &fold).is_some(), "the call has a fold");
    let folded = open(&rt, &fold);
    rt.update(|s, _| s.chat_toggle_stretch(FIRST, PANE, &agent, &fold));
    settle(&mut rt, 3);
    assert_ne!(open(&rt, &fold), folded);
    let folded = open(&rt, &fold);
    focus_message_box(&mut rt);
    press_text(&mut rt, "half a thought");
    let area = chat_area(&rt.state, 2);
    scroll_back(&mut rt, &area);
    let left = in_sight(rt.elements());
    assert!(left.len() > 3, "{left:?}");
    assert_eq!(*rt.state.windows.first().focused_pane, Some(PANE));

    rt.update(cover);
    settle(&mut rt, 3);
    assert_eq!(in_sight(rt.elements()), [], "the page is not drawn");
    settle(&mut rt, 6);
    assert!(rt.state.shown_chats(FIRST).is_empty(), "nothing follows it");
    let asks = rt.state.data.chat_list_asks(&key);
    assert!(asks.is_empty(), "read while it is covered: {asks:?}");
    assert_eq!(open(&rt, &fold), folded, "its reader is kept");

    rt.update(uncover);
    settle(&mut rt, 6);
    assert_eq!(in_sight(rt.elements()), left);
    assert_eq!(open(&rt, &fold), folded);
    let draft = &rt.state.composer(&agent).expect("its message box").draft;
    assert_eq!(draft.text, "half a thought");
    assert_eq!(*rt.state.windows.first().focused_pane, Some(PANE));
}

/// The first window goes on reading the chat's newest message, while the
/// second one's page, scrolled back in the same chat, is under a session.
#[test]
fn back_shows_a_chat_as_it_was_while_another_window_read_its_newest_message() {
    let key = key();
    let (mut rt, b) = two_windows();
    rt.update(|s, tx| {
        s.open_view("Focus", tx);
        alone(s, &key);
    });
    in_window(&mut rt, &b, |s, tx| s.open_view("Focus", tx));
    settle(&mut rt, 6);
    let left = rt
        .with_window(&b, |window| {
            settle(window, 6);
            let area = chat_area(&window.state, 2);
            scroll_back(window, &area);
            in_sight(window.elements())
        })
        .unwrap();
    assert!(!left.is_empty(), "B draws the chat");
    in_window(&mut rt, &b, cover);
    rt.with_window(&b, |window| settle(window, 3)).unwrap();
    wait(&mut rt, "the first window at the newest message", |rt| {
        rt.scroll_at_bottom(&chat_area(&rt.state, 2)) == Some(true)
    });
    settle(&mut rt, 6);
    in_window(&mut rt, &b, uncover);
    let back = rt
        .with_window(&b, |window| {
            settle(window, 6);
            in_sight(window.elements())
        })
        .unwrap();
    assert_eq!(back, left, "B's chat after Back");
}

/// A connected window with a session listed, and the page's Chat pane: its
/// chat's key and viewport.
fn connected() -> (Rig, Arc<Recorder>, ChatKey, String) {
    let (mut rig, a) = listed_with_fonsos();
    let s = &rig.rt.state;
    let (pane, _) = s
        .shown_panes(FIRST)
        .into_iter()
        .find(|(_, component)| *component == Component::Chat)
        .expect("the page's Chat pane");
    let (_, agent) = s.view_of(FIRST).root.pane_subject(pane).unwrap();
    let key = s.data.chat_of(agent).expect("its chat");
    let held = key.clone();
    rig.rt.update(move |s, _| hold(s, &held));
    settle(&mut rig.rt, 6);
    let area = chat_area(&rig.rt.state, pane);
    (rig, a, key, area)
}

#[test]
fn back_from_a_session_shows_the_messages_the_page_was_left_at() {
    let (mut rig, a, key, viewport) = connected();
    scroll_back(&mut rig.rt, &viewport);
    let left = in_sight(rig.rt.elements());
    assert!(!left.is_empty());
    open_session(&mut rig, &a);
    rig.settle();
    assert!(rig.rt.state.shown_chats(FIRST).is_empty());
    assert!(rig.rt.state.data.held_chat_list(&key).is_some());

    back(&mut rig.rt);
    rig.settle();
    assert_eq!(in_sight(rig.rt.elements()), left);
}

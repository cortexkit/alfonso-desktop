//! A Fonso's chat the person had scrolled back in when a session opened over
//! its page. Its old messages stay held, with nothing followed or read for
//! them, through the cuts another window's reading or the chat's own release
//! would make, and Back shows the same row, folds, draft and pane. A chat
//! left at its newest message is held as any chat out of sight is.

use std::time::{Duration, Instant};

use alfonso_core::chat_levels::Level;
use alfonso_core::model::Source;
use alfonso_core::wire::transcript::{
    Before, Key as ChatKey, Message, Readable, State, Transcript,
};
use rune::ElementInfo;
use serde_json::json;

use super::super::chat::back;
use super::*;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{focus_message_box, press_text};
use crate::views::{Component, NodeView as _};

/// The Chat pane of a page that shows one Fonso's chat alone.
const PANE: u64 = 2;
const VIEWPORT: &str = "chat-2";
/// The messages the chat holds, past what a cut leaves of it.
const HELD: usize = 401;
const CUT: usize = 300;

fn rows() -> Vec<Message> {
    (1..=HELD)
        .map(|at| {
            let mut parts = vec![json!({"type": "text", "text": format!("Message {at}")})];
            if at == 399 {
                parts.push(json!({"type": "tool", "tool": "read", "status": "completed"}));
            }
            let role = if at % 2 == 0 { "user" } else { "assistant" };
            serde_json::from_value(json!({
                "messageId": format!("m{at}"), "ordinal": at, "role": role, "parts": parts,
            }))
            .unwrap()
        })
        .collect()
}

/// Holds [`HELD`] messages, with older ones to read, as the chat `key`.
pub(super) fn hold(s: &mut App, key: &ChatKey) {
    let mut chat = Transcript::default();
    chat.messages = rows();
    chat.state = State::Live;
    chat.readable = Readable::Ready;
    chat.older = Some(Before::Cursor("older".into()));
    s.data.transcripts.hold_for_test(key.clone(), chat);
}

/// Shows the rail's first Fonso's chat alone on the page, its session `key`,
/// with the messages of [`hold`]. No connection reads the chat; the test's
/// clock times its cuts in place of one.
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

fn len(s: &App, key: &ChatKey) -> usize {
    s.data.transcripts.of(key).unwrap().messages.len()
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
    let now = Instant::now();
    let mut rt = window_of((1200., 900.));
    let mut agent = String::new();
    rt.update(|s, _| {
        agent = alone(s, &key);
        s.chat_pick(FIRST, &agent, Level::Activity);
        s.set_retention_clock(now);
    });
    settle(&mut rt, 6);
    let open = |rt: &Runtime<App>, id: &str| {
        let reader = rt.state.chat_reader(FIRST, PANE, &agent);
        reader.and_then(|reader| reader.stretch_open(id))
    };
    let fold = rt
        .state
        .chat_reader(FIRST, PANE, &agent)
        .expect("the pane's reader")
        .row_keys()
        .into_iter()
        .find(|id| id.starts_with("run:m399:"))
        .expect("the call has a fold");
    let folded = open(&rt, &fold);
    rt.update(|s, _| s.chat_toggle_stretch(FIRST, PANE, &agent, &fold));
    settle(&mut rt, 3);
    assert_ne!(open(&rt, &fold), folded);
    let folded = open(&rt, &fold);
    focus_message_box(&mut rt);
    press_text(&mut rt, "half a thought");
    scroll_back(&mut rt, VIEWPORT);
    let left = in_sight(rt.elements());
    assert!(left.len() > 3, "{left:?}");
    assert_eq!(*rt.state.windows.first().focused_pane, Some(PANE));
    while rt.state.pop_retention_read().is_some() {}

    rt.update(cover);
    settle(&mut rt, 3);
    assert_eq!(in_sight(rt.elements()), [], "the page is not drawn");
    rt.update(|s, _| s.set_retention_clock(now + Duration::from_secs(3600)));
    settle(&mut rt, 6);
    assert!(rt.state.shown_chats(FIRST).is_empty(), "nothing follows it");
    assert!(rt.state.pop_retention_read().is_none(), "nor reads older");
    assert_eq!(len(&rt.state, &key), HELD);
    assert_eq!(open(&rt, &fold), folded, "its reader is kept");

    rt.update(uncover);
    settle(&mut rt, 6);
    assert_eq!(in_sight(rt.elements()), left);
    assert_eq!(open(&rt, &fold), folded);
    let draft = &rt.state.composer(&agent).expect("its message box").draft;
    assert_eq!(draft.text, "half a thought");
    assert_eq!(*rt.state.windows.first().focused_pane, Some(PANE));
}

/// The first window reads the chat's newest message for over an hour, which
/// cuts its old ones once no other window is at them. The second window's
/// chat is under a session.
#[test]
fn another_window_at_the_newest_message_cuts_only_what_no_covered_chat_goes_back_to() {
    for scrolled in [true, false] {
        let key = key();
        let now = Instant::now();
        let (mut rt, b) = two_windows();
        let b_id = rt.state.windows.id_of(Some(b.as_str()));
        rt.update(|s, tx| {
            s.open_view("Focus", tx);
            alone(s, &key);
            s.set_retention_clock(now);
            s.set_retention_clock_in(b_id, now);
        });
        in_window(&mut rt, &b, |s, tx| s.open_view("Focus", tx));
        settle(&mut rt, 6);
        let left = rt
            .with_window(&b, |window| {
                settle(window, 6);
                if scrolled {
                    scroll_back(window, VIEWPORT);
                }
                in_sight(window.elements())
            })
            .unwrap();
        assert!(!left.is_empty(), "B draws the chat");
        in_window(&mut rt, &b, cover);
        rt.with_window(&b, |window| settle(window, 3)).unwrap();

        wait(&mut rt, "the first window at the newest message", |rt| {
            rt.scroll_at_bottom(VIEWPORT) == Some(true)
                && rt.state.retention_position(VIEWPORT) == Some(true)
        });
        rt.update(|s, _| s.set_retention_clock(now + Duration::from_secs(3600)));
        settle(&mut rt, 6);
        if !scrolled {
            assert_eq!(len(&rt.state, &key), CUT, "B rested at its end");
            continue;
        }
        assert_eq!(len(&rt.state, &key), HELD, "B goes back to an old row");
        in_window(&mut rt, &b, uncover);
        let back = rt
            .with_window(&b, |window| {
                settle(window, 6);
                in_sight(window.elements())
            })
            .unwrap();
        assert_eq!(back, left, "B's chat after Back");
        assert_eq!(len(&rt.state, &key), HELD);

        // Covered again and then closed, the window goes back to nothing.
        in_window(&mut rt, &b, cover);
        settle(&mut rt, 3);
        assert_eq!(len(&rt.state, &key), HELD);
        assert!(rt.request_close_window(&b));
        settle(&mut rt, 6);
        assert_eq!(len(&rt.state, &key), CUT, "after the window closed");
    }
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
    rig.until("the chat followed", |rig| {
        rig.rt.state.data.transcripts.followed(&key)
    });
    let held = key.clone();
    rig.rt.update(move |s, _| hold(s, &held));
    settle(&mut rig.rt, 6);
    (rig, a, key, format!("chat-{pane}"))
}

fn reserved(rig: &Rig, key: &ChatKey) -> bool {
    let transcripts = &rig.rt.state.data.transcripts;
    transcripts.reserved().any(|held| held == key)
}

/// Opens the listed session, and waits for the page's chat to be let go.
fn cover_with_session(rig: &mut Rig, a: &Recorder, key: &ChatKey) {
    open_session(rig, a);
    rig.until("the page's chat let go", |rig| {
        !rig.rt.state.data.transcripts.followed(key)
    });
}

#[test]
fn a_chat_let_go_under_a_session_keeps_the_messages_back_returns_to() {
    let (mut rig, a, key, viewport) = connected();
    scroll_back(&mut rig.rt, &viewport);
    let left = in_sight(rig.rt.elements());
    assert!(!left.is_empty());
    cover_with_session(&mut rig, &a, &key);
    assert_eq!(len(&rig.rt.state, &key), HELD);
    assert!(reserved(&rig, &key));
    // More chats let go since than the app keeps, and it is not the one
    // forgotten.
    rig.rt.update(|s, _| {
        for at in 0..60 {
            let other = ("broca".to_owned(), format!("other-{at}"));
            s.data.transcripts.acquire(&other, false);
            s.data.transcripts.release(&other);
        }
    });
    rig.settle();
    assert_eq!(len(&rig.rt.state, &key), HELD);
    assert!(!rig.rt.state.data.transcripts.followed(&key));

    back(&mut rig.rt);
    rig.until("the chat followed again", |rig| {
        rig.rt.state.data.transcripts.followed(&key) && !reserved(rig, &key)
    });
    rig.settle();
    assert_eq!(len(&rig.rt.state, &key), HELD);
    assert_eq!(in_sight(rig.rt.elements()), left);
}

#[test]
fn a_chat_left_at_its_newest_message_is_cut_as_any_chat_let_go() {
    let (mut rig, a, key, viewport) = connected();
    wait(&mut rig.rt, "the chat at its newest message", |rt| {
        rt.scroll_at_bottom(&viewport) == Some(true)
    });
    rig.settle();
    cover_with_session(&mut rig, &a, &key);
    assert!(!reserved(&rig, &key));
    assert_eq!(len(&rig.rt.state, &key), CUT);
}

#[test]
fn a_chat_no_page_goes_back_to_any_more_is_cut() {
    for case in ["another page", "another session"] {
        let (mut rig, a, key, viewport) = connected();
        scroll_back(&mut rig.rt, &viewport);
        cover_with_session(&mut rig, &a, &key);
        assert!(reserved(&rig, &key), "{case}");
        rig.rt.update(|s, tx| {
            if case == "another page" {
                s.open_view("Fleet", tx);
                assert!(!s.covered(FIRST));
            } else {
                // The Fonso moved to a new session while the page was covered.
                let rows = &mut s.data.residences.rows;
                let home = rows
                    .values_mut()
                    .find_map(|row| {
                        let home = row.residence.as_mut()?;
                        (home.session.as_ref() == Some(&key.1)).then_some(home)
                    })
                    .expect("the Fonso's home");
                home.session = Some("ses_moved".into());
            }
        });
        rig.until("the reservation ended", |rig| !reserved(rig, &key));
        assert_eq!(len(&rig.rt.state, &key), CUT, "{case}");
        rig.settle();
        assert!(!reserved(&rig, &key), "{case}: it does not come back");
    }
}

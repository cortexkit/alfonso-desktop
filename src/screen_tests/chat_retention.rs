use super::{gpu::Pictures, *};
use alfonso_core::{
    model::Source,
    panes::call_dialog::CallId,
    views::{Component, Extent::Fr, Node, row},
    wire::transcript::{self, Before, Message, Readable, State, Transcript},
};
use serde_json::json;
use std::time::{Duration, Instant};

type ChatKey = transcript::Key;
const VIEWPORT: &str = "chat-2";

fn rows(from: u64, through: u64) -> Vec<Message> {
    (from..=through)
        .map(|at| {
            let mut parts = vec![json!({"type":"text", "text":format!("Message {at}")})];
            if matches!(at, 1 | 399 | 401) {
                parts.push(json!({"type":"tool", "tool":"read", "status":"completed"}));
            }
            let role = if at % 2 == 0 { "user" } else { "assistant" };
            serde_json::from_value(json!({
                "messageId":format!("m{at}"), "ordinal":at, "role":role, "parts":parts,
            }))
            .unwrap()
        })
        .collect()
}

fn fixture(second: Option<Component>) -> (Runtime<App>, String, ChatKey, Instant) {
    let mut rt = window_of((1200., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let key = ("broca".into(), "retained-chat".into());
    let now = Instant::now();
    rt.update(|s, _| {
        s.show_alone(agent.clone());
        s.model.source = Source::Live;
        if let Some(second) = second {
            s.set_shown_root(Node::Group {
                id: 1,
                agent: agent.clone(),
                root: Box::new(row(vec![
                    (Node::pane(2, Component::Chat), Fr(1.)),
                    (Node::pane(3, second), Fr(1.)),
                ])),
            });
        }
        let home: alfonso_core::wire::residence::Residence = serde_json::from_value(json!({
            "agentId":agent,"activity":"idle","pendingAskCount":0,
            "residence":{"harness":key.0,"session":key.1,"state":"active"},
        }))
        .unwrap();
        s.data.residences.rows.insert(agent.clone(), home);
        let mut chat = Transcript::default();
        chat.messages = rows(1, 401);
        chat.state = State::Live;
        chat.readable = Readable::Ready;
        chat.older = Some(Before::Cursor("old cursor".into()));
        s.data.transcripts.hold_for_test(key.clone(), chat);
        s.data.call_dialog_calls = Some(Vec::new());
        s.set_retention_clock(now);
    });
    wait(&mut rt, "chat viewport at its end", |rt| {
        rt.scroll_at_bottom(VIEWPORT) == Some(true)
            && rt.state.retention_position(VIEWPORT) == Some(true)
    });
    if let Some(second) = second {
        let scope = match second {
            Component::Chat => "chat-3".to_owned(),
            Component::StepLog => crate::panes::step_log::viewport(3, &key),
            _ => unreachable!(),
        };
        wait(&mut rt, "other viewport at its end", |rt| {
            rt.scroll_at_bottom(&scope) == Some(true)
                && rt.state.retention_position(&scope) == Some(true)
        });
    }
    (rt, agent, key, now)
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

fn at(rt: &mut Runtime<App>, base: Instant, seconds: u64) {
    rt.update(|s, _| s.set_retention_clock(base + Duration::from_secs(seconds)));
    rt.frame(0.);
}

fn len(rt: &Runtime<App>, key: &ChatKey) -> usize {
    rt.state.data.transcripts.of(key).unwrap().messages.len()
}

fn away(rt: &mut Runtime<App>, scope: &str) {
    rt.update(|_, tx| tx.scroll_by(scope, 0., -400.));
    wait(rt, "viewport away from the end", |rt| {
        rt.scroll_at_bottom(scope) == Some(false)
            && rt.state.retention_position(scope) == Some(false)
    });
}

#[test]
fn the_cut_keeps_the_same_pixels_and_the_end_of_the_viewport() {
    let (mut rt, _, key, now) = fixture(None);
    at(&mut rt, now, 59);
    assert_eq!(len(&rt, &key), 401);
    let mut pictures = Pictures::sized(1200, 900);
    let before = pictures.capture(&mut rt);
    at(&mut rt, now, 60);
    wait(
        &mut rt,
        "history cut with viewport still at the end",
        |rt| len(rt, &key) == 300 && rt.scroll_at_bottom(VIEWPORT) == Some(true),
    );
    assert!(
        before == pictures.capture(&mut rt),
        "cutting old rows changed the window's picture"
    );
}

#[test]
fn a_reader_away_from_the_end_is_not_cut_and_returning_restarts_the_wait() {
    let (mut rt, _, key, now) = fixture(None);
    away(&mut rt, VIEWPORT);
    at(&mut rt, now, 0);
    at(&mut rt, now, 3600);
    assert_eq!(
        len(&rt, &key),
        401,
        "a scrolled-back reader must not be cut"
    );
    rt.update(|_, tx| tx.scroll_to_bottom_instant(VIEWPORT));
    wait(&mut rt, "reader returned to the end", |rt| {
        rt.scroll_at_bottom(VIEWPORT) == Some(true)
            && rt.state.retention_position(VIEWPORT) == Some(true)
    });
    at(&mut rt, now, 3659);
    assert_eq!(len(&rt, &key), 401, "60 seconds must pass after the return");
    at(&mut rt, now, 3660);
    wait(&mut rt, "history cut after return", |rt| {
        len(rt, &key) == 300
    });
}

#[test]
fn both_chat_panes_must_be_at_the_end() {
    let (mut rt, _, key, now) = fixture(Some(Component::Chat));
    away(&mut rt, "chat-3");
    assert_eq!(rt.scroll_at_bottom(VIEWPORT), Some(true));
    at(&mut rt, now, 3600);
    assert_eq!(
        len(&rt, &key),
        401,
        "one pane is still reading the same chat"
    );
}

#[test]
fn the_step_log_on_the_same_transcript_can_veto_the_cut() {
    let (mut rt, _, key, now) = fixture(Some(Component::StepLog));
    away(&mut rt, &crate::panes::step_log::viewport(3, &key));
    assert_eq!(rt.scroll_at_bottom(VIEWPORT), Some(true));
    at(&mut rt, now, 3600);
    assert_eq!(len(&rt, &key), 401, "the Step log is reading older rows");
}

#[test]
fn an_open_call_for_the_chat_keeps_its_history() {
    let (mut rt, _, key, now) = fixture(None);
    rt.update(|s, tx| {
        assert!(crate::dialog::call::reopen(
            s,
            &key,
            &CallId {
                message: "m401".into(),
                part: 1
            },
            tx
        ))
    });
    wait(&mut rt, "call dialog open", |rt| {
        matches!(
            &*rt.state.windows.first().dialog,
            Some(crate::dialog::Dialog::Call(_))
        )
    });
    at(&mut rt, now, 3600);
    assert_eq!(
        len(&rt, &key),
        401,
        "the open call still reads the transcript"
    );
}

#[test]
fn a_replaced_chat_pages_again_even_with_the_same_number_of_rows() {
    let (mut rt, agent, key, now) = fixture(None);
    rt.update(|s, _| s.set_chat_level(crate::state::FIRST, 2, Some(Level::Everything)));
    wait(&mut rt, "the pane's own reader", |rt| {
        rt.state
            .chat_reader(crate::state::FIRST, 2, &agent)
            .is_some_and(|reader| reader.level == Level::Everything)
    });
    at(&mut rt, now, 60);
    wait(&mut rt, "history cut", |rt| len(rt, &key) == 300);
    rt.update(|_, tx| tx.scroll_to_y(VIEWPORT, 0.));
    wait(&mut rt, "a request for older messages", |rt| {
        rt.state.data.transcripts.of(&key).unwrap().reading_older
    });
    assert!(
        !rt.state
            .chat_reader(crate::state::FIRST, 2, &agent)
            .unwrap()
            .wants_older()
    );
    rt.update(|s, _| {
        let old = s.pop_retention_read().unwrap();
        s.data.update_transcript(&key, |held| {
            held.apply_test(
                &key,
                transcript::Update::Replaced(rows(102, 401), Some(Before::Ordinal(102))),
            );
            held.apply_older(
                &key,
                &old,
                Ok(transcript::page(br#"{"result":{"messages":[]}}"#).unwrap()),
            );
            while let Some(asked) = held.begin_wakes(&key, now) {
                held.apply_wakes(&key, &asked, Ok(Default::default()), now);
            }
        });
    });
    wait(&mut rt, "a fresh read from the same cursor", |rt| {
        rt.state.data.transcripts.of(&key).unwrap().reading_older
    });
    rt.update(|s, _| {
        let current = s.pop_retention_read().unwrap();
        assert!(s.pop_retention_read().is_none());
        let mut page = transcript::page(br#"{"result":{"messages":[]}}"#).unwrap();
        page.messages = rows(2, 101);
        s.data.update_transcript(&key, |held| {
            held.apply_older(&key, &current, Ok(page));
            while let Some(asked) = held.begin_wakes(&key, now) {
                held.apply_wakes(&key, &asked, Ok(Default::default()), now);
            }
        });
    });
    wait(&mut rt, "the fresh older rows", |rt| len(rt, &key) == 400);
    rt.update(|_, tx| tx.scroll_to_y(VIEWPORT, 0.));
    wait(&mut rt, "the first message from the new read", |rt| {
        top_of(rt, "Message 2").is_some()
    });
}

#[test]
fn scrolling_back_after_a_cut_requests_and_shows_the_older_page_again() {
    let (mut rt, _, key, now) = fixture(None);
    at(&mut rt, now, 60);
    wait(&mut rt, "history cut", |rt| len(rt, &key) == 300);
    assert_eq!(
        rt.state.data.transcripts.of(&key).unwrap().older,
        Some(Before::Ordinal(102))
    );
    rt.update(|_, tx| tx.scroll_to_y(VIEWPORT, 0.));
    wait(&mut rt, "a read before the new oldest row", |rt| {
        rt.state.data.transcripts.of(&key).unwrap().reading_older
    });
    rt.update(|s, _| {
        let asked = s
            .pop_retention_read()
            .expect("scrolling produced an older-page request");
        let mut page = transcript::page(br#"{"result":{"messages":[]}}"#).unwrap();
        page.messages = rows(2, 101);
        s.data.update_transcript(&key, |held| {
            held.apply_older(&key, &asked, Ok(page));
            while let Some(asked) = held.begin_wakes(&key, now) {
                held.apply_wakes(&key, &asked, Ok(Default::default()), now);
            }
        });
    });
    wait(&mut rt, "the older page prepended", |rt| {
        len(rt, &key) == 400
    });
    rt.update(|_, tx| tx.scroll_to_y(VIEWPORT, 0.));
    wait(&mut rt, "the first re-read message is visible", |rt| {
        top_of(rt, "Message 2").is_some()
    });
}

fn fold(rt: &mut Runtime<App>, agent: &str, ordinal: u64) -> (String, bool) {
    let prefix = format!("run:m{ordinal}:");
    let reader = rt
        .state
        .chat_reader(crate::state::FIRST, 2, agent)
        .expect("the projected reader");
    let id = reader
        .row_keys()
        .into_iter()
        .find(|id| id.starts_with(&prefix))
        .expect("the call has a fold");
    let before = reader.stretch_open(&id).unwrap();
    rt.update(|s, _| s.chat_toggle_stretch(crate::state::FIRST, 2, agent, &id));
    wait(rt, "fold flipped", |rt| {
        rt.state
            .chat_reader(crate::state::FIRST, 2, agent)
            .unwrap()
            .stretch_open(&id)
            == Some(!before)
    });
    (id, !before)
}

#[test]
fn leaving_a_chat_drops_its_projection_and_ring_but_keeps_the_fold() {
    let (mut rt, agent, key, now) = fixture(None);
    rt.update(|s, _| s.chat_pick(crate::state::FIRST, &agent, Level::Activity));
    rt.frame(0.);
    let (id, open) = fold(&mut rt, &agent, 399);
    assert!(rt.state.has_remembered_fold(2, &key, &id));
    at(&mut rt, now, 60);
    wait(&mut rt, "history cut", |rt| len(rt, &key) == 300);
    let root = rt.state.view_of(crate::state::FIRST).root.clone();
    for scrolled_back in [false, true] {
        rt.update(|s, _| s.pick_chat_ring(crate::state::FIRST, 2, &agent, Some(id.clone())));
        assert_eq!(
            rt.state
                .chat_reader(crate::state::FIRST, 2, &agent)
                .unwrap()
                .ringed(),
            Some(id.as_str())
        );
        if scrolled_back {
            away(&mut rt, VIEWPORT);
        }
        rt.update(|s, _| s.show_pane_alone(agent.clone(), Component::Board));
        wait(&mut rt, "the unshown chat and pane reader released", |rt| {
            rt.state.held_chat(&agent).is_none()
                && rt
                    .state
                    .chat_reader(crate::state::FIRST, 2, &agent)
                    .is_none()
        });
        rt.update(|s, _| s.set_shown_root(root.clone()));
        wait(&mut rt, "rebuilt chat at the newest end", |rt| {
            rt.state.held_chat(&agent).is_some() && rt.scroll_at_bottom(VIEWPORT) == Some(true)
        });
        let reader = rt
            .state
            .chat_reader(crate::state::FIRST, 2, &agent)
            .unwrap();
        assert_eq!(
            reader.stretch_open(&id),
            Some(open),
            "the surviving fold was restored"
        );
        assert_eq!(
            reader.ringed(),
            None,
            "the hidden reader's ring must not be restored"
        );
    }
}

#[test]
fn removing_a_stretch_forgets_only_its_pick_even_if_the_same_page_returns() {
    check_replaced_pick(false);
    check_replaced_pick(true);
}

fn check_replaced_pick(keep_count: bool) {
    let (mut rt, agent, key, _) = fixture(None);
    let first = crate::state::FIRST;
    let replace = |rt: &mut Runtime<App>, last: u64| {
        let mut page = rows(398, last);
        if keep_count && last == 400 {
            page.extend(rows(402, 402));
        }
        page[1] = serde_json::from_value(json!({
            "messageId": "m399", "ordinal": 399, "role": "assistant",
            "parts": [
                {"type":"reasoning", "text":"Check the first result before continuing."},
                {"type":"tool", "tool":"read", "status":"completed"}
            ]
        }))
        .unwrap();
        rt.update(|s, _| {
            s.data.update_transcript(&key, |held| {
                held.apply_test(&key, transcript::Update::Replaced(page, None));
            });
        });
        // A refresh cancels older reads immediately. The new messages only
        // appear once the service says which of them woke the agent.
        rt.frame(0.);
        rt.update(|s, _| {
            s.data.update_transcript(&key, |held| {
                while let Some(read) = held.begin_wakes(&key, Instant::now()) {
                    held.apply_wakes(&key, &read, Ok(Default::default()), Instant::now());
                }
            });
        });
        rt.frame(0.);
        let chat = rt.state.data.transcripts.of(&key).unwrap();
        assert_eq!(
            chat.messages.len(),
            if keep_count || last == 401 { 4 } else { 3 }
        );
        assert_eq!(
            chat.messages.iter().any(|m| m.message_id == "m401"),
            last == 401
        );
    };
    rt.update(|s, _| s.chat_pick(first, &agent, Level::Work));
    replace(&mut rt, 401);
    let (kept, open) = fold(&mut rt, &agent, 399);
    assert!(open);
    rt.update(|s, _| s.chat_toggle_thinking(first, 2, &agent, "m399:0"));
    let (gone, closed) = fold(&mut rt, &agent, 401);
    assert!(!closed);
    for id in [&kept[..], "m399:0", &gone[..]] {
        assert!(rt.state.has_remembered_fold(2, &key, id), "{id} was chosen");
    }
    replace(&mut rt, 400);
    wait(&mut rt, "last stretch gone", |rt| {
        rt.state
            .chat_reader(first, 2, &agent)
            .unwrap()
            .stretch_open(&gone)
            .is_none()
    });
    assert!(rt.state.has_remembered_fold(2, &key, &kept));
    assert!(rt.state.has_remembered_fold(2, &key, "m399:0"));
    assert!(
        !rt.state.has_remembered_fold(2, &key, &gone),
        "the removed choice must not return"
    );
    replace(&mut rt, 401);
    wait(&mut rt, "returning stretch at the level's default", |rt| {
        let reader = rt.state.chat_reader(first, 2, &agent).unwrap();
        reader.stretch_open(&gone) == Some(true)
            && reader.stretch_open(&kept) == Some(true)
            && reader.fold_choice("m399:0").is_some()
    });
}

#[test]
fn a_dropped_row_loses_its_remembered_fold() {
    let (mut rt, agent, key, now) = fixture(None);
    rt.update(|s, _| s.chat_pick(crate::state::FIRST, &agent, Level::Activity));
    rt.frame(0.);
    let (id, _) = fold(&mut rt, &agent, 1);
    assert!(rt.state.has_remembered_fold(2, &key, &id));
    at(&mut rt, now, 60);
    wait(&mut rt, "history cut", |rt| len(rt, &key) == 300);
    assert!(
        !rt.state.has_remembered_fold(2, &key, &id),
        "a cut must remove the saved choice for the dropped row"
    );
}

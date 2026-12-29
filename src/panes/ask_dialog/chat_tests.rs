use std::{cell::Cell, rc::Rc, time::Instant};

use alfonso_core::{
    gate::Gate,
    model::{ClosedAsk, Closing, ThreadEntry},
};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::{
    AskScene, ask_scene,
    chat::levels::Level,
    screen_tests::{click, rect_of, settle, top_of, window_of},
};

const ID: &str = "ask_thread_test";
const OTHER: &str = "ask_other_test";
const QUESTION_TEXT: &str = "Which entrance should the group use?";
const WRITTEN: &str = "The north gate is accessible after six.";

/// The card of the chat's call number `at`.
fn the_card(at: usize) -> String {
    let id = alfonso_chat::list::thing::key(
        &format!("stored#k{at}"),
        alfonso_chat::list::shared::Kind::Call,
    );
    format!("ask-reply-{id}")
}

fn append(id: Option<&str>, failed: bool, at: i64) -> Value {
    let mut input = json!({"action": "append", "text": WRITTEN});
    if let Some(id) = id {
        input["id"] = json!(id);
    }
    json!({"type": "tool", "tool": "ask", "input": input, "isError": failed,
           "startedAtMs": at, "finishedAtMs": at + 1})
}

fn chat(s: &mut App, parts: Vec<Value>, level: Level) {
    let agent = crate::rail::order(&s.model, None)[0].id.clone();
    let row = json!({"messageId": "stored", "ordinal": 1, "role": "assistant", "parts": parts});
    s.show_alone(agent.clone());
    crate::chat::scenes::give_page(s, &agent, &json!({"messages": [row]}), level);
}

fn window(size: (f32, f32), make: impl FnOnce(&mut App) + 'static) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(move |s, _| {
        ask_scene(s, AskScene::Plain);
        s.close_dialog(crate::state::FIRST);
        let ask = s.model.asks.last_mut().unwrap();
        ask.id = ID.into();
        ask.q = QUESTION_TEXT.into();
        make(s);
    });
    settle(&mut rt, 4);
    rt
}

fn card(rt: &Runtime<App>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap()
}

fn opened(rt: &Runtime<App>) -> &Opened {
    let Some(Dialog::Ask(opened)) = &*rt.state.windows.first().dialog else {
        panic!("the ask dialog did not open")
    };
    opened
}

fn close(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    settle(rt, 3);
}

fn press_card(rt: &mut Runtime<App>, key: &str) {
    let hit = rect_of(rt, key).unwrap();
    click(rt, hit);
    settle(rt, 3);
}

#[test]
fn append_cards_show_the_question_and_never_the_written_words_at_any_level() {
    for level in Level::ALL {
        let rt = window((1050., 780.), move |s| {
            chat(
                s,
                vec![append(Some(ID), false, 10), append(Some(ID), false, 20)],
                level,
            );
        });
        if level == Level::Conversation {
            assert!(top_of(&rt, "Wrote on an ask").is_none());
            assert!(rect_of(&rt, &the_card(0)).is_none());
            assert!(rect_of(&rt, &the_card(1)).is_none());
            assert!(top_of(&rt, WRITTEN).is_none());
            continue;
        }
        assert!(top_of(&rt, "Wrote on an ask").is_some());
        assert!(top_of(&rt, QUESTION_TEXT).is_some());
        assert!(
            !rt.elements().iter().any(|e| {
                e.text.as_deref().is_some_and(|text| text.contains(WRITTEN))
                    || e.label
                        .as_deref()
                        .is_some_and(|label| label.contains(WRITTEN))
            }),
            "written words leaked into the chat"
        );
        for at in [0, 1] {
            let card = card(&rt, &the_card(at));
            assert_eq!(card.role, "button");
            assert_eq!(
                card.label.unwrap(),
                format!("Wrote on an ask: {QUESTION_TEXT}")
            );
        }
    }
}

#[test]
fn append_without_a_known_question_is_header_only_and_without_an_id_takes_no_press() {
    let mut rt = window((1100., 800.), |s| {
        chat(
            s,
            vec![append(None, false, 10), append(Some(OTHER), false, 20)],
            Level::Activity,
        );
    });
    assert!(top_of(&rt, "Wrote on an ask").is_some());
    assert!(top_of(&rt, QUESTION_TEXT).is_none());
    let nameless = card(&rt, &the_card(0));
    assert_ne!(nameless.role, "button");
    assert!(!nameless.focusable);
    press_card(&mut rt, &the_card(0));
    assert!(rt.state.windows.first().dialog.is_none());
    let unknown = card(&rt, &the_card(1));
    assert_eq!(unknown.label.as_deref(), Some("Wrote on an ask"));
    assert_eq!(
        nameless.rect[3], unknown.rect[3],
        "both cards have only their heading"
    );
}

#[test]
fn append_with_an_unread_id_opens_the_read_only_placeholder_by_key() {
    let mut rt = window((1100., 800.), |s| {
        chat(s, vec![append(Some(OTHER), false, 20)], Level::Activity);
    });
    rt.update(|_, tx| tx.focus(the_card(0), true));
    settle(&mut rt, 2);
    assert!(card(&rt, &the_card(0)).focused);
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    settle(&mut rt, 3);
    assert_eq!(opened(&rt).id, OTHER);
    assert!(opened(&rt).closed.is_some());
    assert_eq!(
        read_due(&rt.state, crate::state::FIRST)
            .map(|(id, _)| id)
            .as_deref(),
        Some(OTHER)
    );
    assert!(rect_of(&rt, QUESTION).is_none());
}

#[test]
fn append_for_an_ask_known_to_be_pruned_is_words_only() {
    let mut rt = window((1100., 800.), |s| {
        s.data
            .ask_calls
            .apply_ending(OTHER, Ok(None), Instant::now());
        chat(s, vec![append(Some(OTHER), false, 20)], Level::Activity);
    });
    assert!(top_of(&rt, "Wrote on an ask").is_some());
    assert_ne!(card(&rt, &the_card(0)).role, "button");
    press_card(&mut rt, &the_card(0));
    assert!(rt.state.windows.first().dialog.is_none());
}

#[test]
fn failed_append_is_a_work_row_not_a_card() {
    let rt = window((1100., 800.), |s| {
        chat(s, vec![append(Some(ID), true, 10)], Level::Everything);
    });
    assert!(top_of(&rt, "Answered your note on the ask").is_some());
    assert!(rect_of(&rt, &the_card(0)).is_none());
    assert!(top_of(&rt, "Wrote on an ask").is_none());
}

#[test]
fn append_opens_the_named_waiting_ask_to_answer_and_the_named_closed_ask_read_only() {
    let mut rt = window((1250., 850.), |s| {
        let mut other = s.model.asks.last().unwrap().clone();
        other.id = OTHER.into();
        other.q = "The other ask from this same Fonso".into();
        s.model.asks.insert(0, other);
        chat(s, vec![append(Some(ID), false, 10)], Level::Activity);
    });
    press_card(&mut rt, &the_card(0));
    assert_eq!(opened(&rt).id, ID);
    assert!(
        rect_of(&rt, "option-1").is_some(),
        "waiting ask can be answered"
    );
    close(&mut rt);
    rt.update(|s, _| {
        let at = s.model.asks.iter().position(|ask| ask.id == ID).unwrap();
        let model = &mut *s.model;
        let ask = model.asks.remove(at);
        model
            .closed_asks
            .entry(ask.agent.clone())
            .or_default()
            .push(ClosedAsk {
                id: ID.into(),
                question: ask.q,
                outcome: "dismissed".into(),
                answer: None,
                closed_at: model.now,
                ..ClosedAsk::default()
            });
    });
    settle(&mut rt, 3);
    assert!(
        top_of(&rt, QUESTION_TEXT).is_some(),
        "question comes from the listed closed ask"
    );
    press_card(&mut rt, &the_card(0));
    assert_eq!(opened(&rt).id, ID);
    assert!(opened(&rt).closed.is_some());
    assert!(rect_of(&rt, "ask-outcome").is_some());
    assert!(
        rect_of(&rt, "option-1").is_none(),
        "closed ask can only be read"
    );
}

#[test]
fn an_earlier_openable_cards_question_takes_precedence_over_the_closed_list() {
    const EARLIER: &str = "The question as it was originally asked";
    let mut rt = window((1150., 850.), |s| {
        let model = &mut *s.model;
        let ask = model.asks.last().unwrap();
        model
            .closed_asks
            .entry(ask.agent.clone())
            .or_default()
            .push(ClosedAsk {
                id: ID.into(),
                question: "The closed-list wording".into(),
                outcome: "dismissed".into(),
                answer: None,
                closed_at: model.now,
                ..ClosedAsk::default()
            });
        chat(
            s,
            vec![
                json!({"type": "tool", "tool": "ask", "callKey": "ck_create", "input": {"question": EARLIER},
                       "record": {"action": "create", "askId": ID}}),
                append(Some(ID), false, 10),
            ],
            Level::Activity,
        );
    });
    let label = |rt: &Runtime<App>| card(rt, &the_card(1)).label.unwrap();
    assert_eq!(label(&rt), format!("Wrote on an ask: {QUESTION_TEXT}"));
    rt.update(|s, _| {
        let ask = s.model.asks.last().unwrap().clone();
        assert_eq!(ask.id, ID);
        s.model.asks.retain(|ask| ask.id != ID);
        let ended = alfonso_chat::ask_calls::Closing::Dismissed { at: 20, note: None };
        s.data
            .ask_calls
            .apply_ending(ID, Ok(Some((ask, ended))), Instant::now());
        *s.data.asks_read += 1;
    });
    settle(&mut rt, 3);
    assert_eq!(label(&rt), format!("Wrote on an ask: {EARLIER}"));
}

fn long_thread(s: &mut App, repeated: bool) {
    let ask = s.model.asks.last_mut().unwrap();
    ask.thread = (0..40)
        .map(|at| ThreadEntry {
            who: "agent".into(),
            text: if at == 24 || (repeated && at == 1) {
                WRITTEN.into()
            } else {
                format!("Thread entry {at}")
            },
            at_ms: 1000 * at,
            attachments: Vec::new(),
            delivered_ms: None,
        })
        .collect();
}

fn bubble_in_sight(rt: &Runtime<App>, viewport: &str, index: usize) -> bool {
    let [_, view_y, _, view_h] = rect_of(rt, viewport).unwrap();
    let Some([_, y, _, h]) = rect_of(rt, &parts::bubble_key(index)) else {
        return false;
    };
    y + 1. >= view_y && y + h <= view_y + view_h + 1.
}

#[test]
fn append_opens_at_its_written_entry_in_both_layouts_and_leaves_later_scroll_alone() {
    for (size, viewport) in [
        ((1400., 900.), "ask-details"),
        ((710., 680.), "ask-sections"),
    ] {
        let mut rt = window(size, |s| {
            long_thread(s, false);
            chat(s, vec![append(Some(ID), false, 24_001)], Level::Activity);
        });
        press_card(&mut rt, &the_card(0));
        assert!(
            bubble_in_sight(&rt, viewport, 24),
            "opening did not reveal the written entry in {viewport}"
        );
        let [x, y, w, h] = rect_of(&rt, viewport).unwrap();
        rt.wheel(x + w / 2., y + h / 2., -2400.);
        settle(&mut rt, 4);
        assert!(
            !bubble_in_sight(&rt, viewport, 24),
            "the person could not scroll away"
        );
        let scrolled = rect_of(&rt, "ask-bubble-24");
        rt.update(|s, _| s.model.asks.last_mut().unwrap().thread[0].at_ms += 1);
        settle(&mut rt, 3);
        assert_eq!(
            rect_of(&rt, "ask-bubble-24"),
            scrolled,
            "redrawing fought the person's scroll"
        );
        assert!(!bubble_in_sight(&rt, viewport, 24));
    }
}

#[test]
fn append_with_repeated_text_reveals_the_entry_nearest_the_call_time() {
    let mut rt = window((1400., 900.), |s| {
        long_thread(s, true);
        chat(s, vec![append(Some(ID), false, 24_001)], Level::Activity);
    });
    press_card(&mut rt, &the_card(0));
    assert!(
        bubble_in_sight(&rt, "ask-details", 24),
        "the closer copy was not revealed"
    );
    assert!(
        !bubble_in_sight(&rt, "ask-details", 1),
        "the first copy was revealed instead"
    );
}

#[test]
fn a_closed_append_card_waits_for_the_whole_ask_before_revealing_its_entry() {
    let mut rt = window((1400., 900.), |s| {
        long_thread(s, false);
        chat(s, vec![append(Some(ID), false, 24_001)], Level::Activity);
    });
    let ask = rt.state.model.asks.last().unwrap().clone();
    rt.update(|s, _| s.model.asks.retain(|ask| ask.id != ID));
    settle(&mut rt, 2);
    press_card(&mut rt, &the_card(0));
    assert!(opened(&rt).closed.is_some());
    assert!(rect_of(&rt, "ask-bubble-24").is_none());
    rt.update(move |s, _| {
        read_asked(s, crate::state::FIRST, true);
        let closing = Closing::Dismissed {
            at: s.model.now,
            note: None,
        };
        land_closed(s, ID, Ok(Some((ask, closing))));
    });
    settle(&mut rt, 3);
    assert!(bubble_in_sight(&rt, "ask-details", 24));
}

#[test]
fn opening_a_thread_card_sends_nothing_and_leaves_drafts_alone_even_under_a_script() {
    for scripted in [false, true] {
        let requests = Rc::new(Cell::new(0));
        let record = requests.clone();
        let question_key = ask_key(ID, super::ASKED);
        let mut rt = window((1300., 850.), move |s| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            if scripted {
                s.windows.first_mut().gate.look_only();
            }
            s.panes.ask_dialog.wire = Some(Box::new(move |_, _| {
                record.set(record.get() + 1);
                None
            }));
            s.drafts
                .set_text(&question_key, "An unsent question".into());
            long_thread(s, false);
            chat(s, vec![append(Some(ID), false, 24_000)], Level::Activity);
        });
        assert_eq!(rt.state.windows.first().gate.looks_only(), scripted);
        let question_key = ask_key(ID, super::ASKED);
        let answer_key = ask_key(ID, super::ANSWER);
        let before = rt.state.drafts.get(&question_key).cloned();
        let writes = rt.state.drafts.writes;
        press_card(&mut rt, &the_card(0));
        assert_eq!(opened(&rt).id, ID);
        assert_eq!(requests.get(), 0);
        assert_eq!(rt.state.drafts.get(&question_key), before.as_ref());
        assert!(rt.state.drafts.get(&answer_key).is_none());
        assert_eq!(rt.state.drafts.writes, writes);
    }
}

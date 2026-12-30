use alfonso_core::drafts::ask_key;
use alfonso_core::model::{AskOption, Form, Question, QuestionKind, Secret};
use alfonso_core::voice::Session;
use alfonso_core::voice::engine::{Audio, Recognizer};
use rune::Runtime;
use serde_json::json;

use super::super::{Here, Spot, start_recording, take_audio};
use super::*;
use crate::screen_tests::{click, press_text, rect_of, settle, window_of};
use crate::{ApprovalScene, AskScene};

fn begin(s: &mut App, at: VoiceBox, agent: &str, prefix: String, terms: &[&str]) {
    s.voice.here = Some(Here {
        records: true,
        recognizer: Recognizer::Ready,
    });
    s.voice.set_pack(
        agent,
        Pack {
            audio: Audio::MayLeave,
            version: None,
            bias_remote: false,
            terms: terms
                .iter()
                .map(|text| json!({"text":text,"weight":1.0}))
                .collect(),
        },
    );
    let spot = Spot {
        at: at.clone(),
        alfonso: Some(agent.into()),
        field: prefix.clone(),
        prefix,
    };
    s.voice
        .show(spot, s.windows.first_id(), Session::recording());
    start_recording(s, &at);
}

fn ask_box(rt: &Runtime<App>) -> (VoiceBox, String) {
    let ask = rt.state.model.asks.last().expect("the question is listed");
    (
        VoiceBox::Ask {
            ask: ask.id.clone(),
            answer: false,
        },
        ask.agent.clone(),
    )
}

fn begin_ask(rt: &mut Runtime<App>) -> VoiceBox {
    let (at, agent) = ask_box(rt);
    rt.update(|s, _| {
        if let Some(row) = s.model.agents.iter_mut().find(|row| row.id == agent) {
            row.name = "Sable".into();
            row.project = "Orchard".into();
        }
        begin(
            s,
            at.clone(),
            &agent,
            "ask-question-field".into(),
            &["Unrelated", "Occipital"],
        )
    });
    at
}

fn finish(rt: &mut Runtime<App>, at: &VoiceBox) -> Vec<String> {
    rt.update(|s, _| take_audio(s, at));
    rt.state
        .voice
        .held(at)
        .unwrap()
        .hints
        .iter()
        .map(|term| term.text.clone())
        .collect()
}

fn type_in(rt: &mut Runtime<App>, field: &str, words: &str) {
    let rect = (0..30)
        .find_map(|_| {
            rt.frame(0.05);
            rect_of(rt, field)
        })
        .unwrap_or_else(|| panic!("the field {field} is shown"));
    click(rt, rect);
    press_text(rt, words);
    settle(rt, 2);
}

#[test]
fn voice_hints_use_the_question_and_options_visible_when_the_microphone_stops() {
    let mut rt = window_of((1080., 960.));
    rt.update(|s, _| {
        crate::ask_scene(s, AskScene::Plain);
        s.model.asks.last_mut().unwrap().q = "First question for Claude".into();
    });
    type_in(&mut rt, "ask-question-field", "Unsent CortexKit");
    let at = begin_ask(&mut rt);
    rt.update(|s, _| {
        let ask = s.model.asks.last_mut().unwrap();
        ask.q = "Record Occipital for [Fonso](https://example.test/Claude)".into();
        ask.options =
            vec![serde_json::from_value::<AskOption>(json!({"label":"Choose Alfonso"})).unwrap()];
        ask.context = Some("Background about Fonsos".into());
    });
    let (VoiceBox::Ask { ask, .. }, agent) = ask_box(&rt) else {
        unreachable!()
    };
    assert!((0..30).any(|_| {
        rt.frame(0.05);
        crate::panes::ask_dialog::words_for_speech(
            &rt.state,
            rt.state.windows.first_id(),
            &ask,
            &agent,
        )
        .and_then(|words| words.into_iter().next())
        .as_deref()
            == Some("Record Occipital for Fonso")
    }));
    assert_eq!(
        finish(&mut rt, &at),
        ["Occipital", "Fonso", "Alfonso", "Unrelated"]
    );
}

#[test]
fn voice_hints_do_not_use_answers_in_the_other_fields_of_a_three_field_form() {
    let mut rt = window_of((1080., 960.));
    rt.update(|s, _| {
        crate::ask_scene(s, AskScene::Form);
        let ask = s.model.asks.last_mut().unwrap();
        ask.q = "What should Fonso do with Occipital?".into();
        ask.form = Some(Form {
            revision: 1,
            questions: ["First", "Second", "Third"]
                .map(|title| Question {
                    id: title.to_lowercase(),
                    title: title.into(),
                    subtitle: None,
                    kind: QuestionKind::Text,
                    recommended: None,
                })
                .to_vec(),
            earlier: Vec::new(),
        });
    });
    let (VoiceBox::Ask { ask, .. }, _) = ask_box(&rt) else {
        unreachable!()
    };
    for (index, id, answer) in [(1, "second", "Claude"), (2, "third", "CortexKit")] {
        type_in(&mut rt, &format!("ask-form-field-{index}"), answer);
        let key = ask_key(&ask, &format!("form/{id}"));
        assert_eq!(rt.state.drafts.get(&key).unwrap().text, answer);
    }
    let at = begin_ask(&mut rt);
    assert_eq!(finish(&mut rt, &at), ["Occipital", "Fonso", "Unrelated"]);
}

#[test]
fn voice_hints_do_not_read_a_permission_card_or_its_secret_field() {
    for (scene, field) in [
        (ApprovalScene::Ordinary, None),
        (ApprovalScene::Typed, Some("approval-secret")),
    ] {
        let mut rt = window_of((1080., 960.));
        rt.update(|s, _| crate::approval_scene(s, scene));
        if let Some(field) = field {
            type_in(&mut rt, field, "Claude CortexKit");
        }
        let at = begin_ask(&mut rt);
        assert!(finish(&mut rt, &at).is_empty());
    }

    let mut rt = window_of((1080., 960.));
    rt.update(|s, _| {
        crate::ask_scene(s, AskScene::Plain);
        s.model.asks.last_mut().unwrap().secret = Some(Secret::Field {
            label: "CortexKit".into(),
            max_bytes: 64,
        });
    });
    let at = begin_ask(&mut rt);
    assert!(finish(&mut rt, &at).is_empty());
}

#[test]
fn voice_hints_forget_an_ask_that_closed_while_recording() {
    let mut rt = window_of((1080., 960.));
    rt.update(|s, _| {
        crate::ask_scene(s, AskScene::Plain);
        s.model.asks.last_mut().unwrap().q = "Record Occipital for Fonso".into();
    });
    let at = begin_ask(&mut rt);
    rt.update(|s, _| s.model.asks.clear());
    assert!(finish(&mut rt, &at).is_empty());
}

#[test]
fn voice_hints_rank_the_shown_chats_names_not_its_unsent_draft() {
    let mut rt = window_of((1080., 960.));
    rt.update(|s, _| crate::voice::scenes::chat(s, None));
    let window = rt.state.windows.first_id();
    let (pane, _) = rt
        .state
        .panes_in_sight(window)
        .into_iter()
        .find(|(_, component)| component.is_chat())
        .unwrap();
    let (_, agent) = rt.state.view_of(window).root.pane_subject(pane).unwrap();
    let agent = agent.to_owned();
    let at = VoiceBox::Chat {
        agent: agent.clone(),
    };
    rt.update(|s, _| {
        let row = s
            .model
            .agents
            .iter_mut()
            .find(|row| row.id == agent)
            .unwrap();
        row.name = "Occipital".into();
        row.project = "Colliculus".into();
        s.chat_draft_field(window, &agent, None)
            .insert("Unsent Claude CortexKit");
        s.keep_chat_draft(window, &agent);
    });
    assert_eq!(
        rt.state.composer(&agent).unwrap().draft.text,
        "Unsent Claude CortexKit"
    );
    let start = |s: &mut App| {
        begin(
            s,
            at.clone(),
            &agent,
            format!("chat-{pane}"),
            &["Unrelated", "Occipital", "Colliculus"],
        )
    };
    rt.update(|s, _| start(s));
    assert_eq!(
        finish(&mut rt, &at),
        ["Occipital", "Colliculus", "Unrelated"]
    );

    rt.update(|s, _| {
        start(s);
        s.show_view_keyed(crate::views::NEEDS_PLACE);
    });
    assert!(finish(&mut rt, &at).is_empty());
}

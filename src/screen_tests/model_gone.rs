//! A chat whose model can't be used any more: the model under the message box,
//! the picker, and the choice under a message that ended for that, by pointer
//! and by keyboard.

use alfonso_core::wire::{Op, outbox::SendState};
use rune::ElementInfo;
use rune::accesskit::{Role, Toggled};
use serde_json::{Value, json};

use super::*;
use crate::dialog::{Dialog, model};

const SURE: &str = "No key or sign-in is left for this model. Choose another one.";
const LABEL: &str = "model";
const NAME: &str = "GPT-6 Luna";
const CANT: &str = "can\u{2019}t be used";
const SENT: &str = "scene-model-gone";

fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        show(s);
        s.chat_sends = Some(Vec::new());
        // The picker's own read, with a list that has nothing for the model.
        s.data.agent_dialogs.calls = Some(Box::new(|op, _| {
            assert_eq!(op, Op::RoutingHeadChoices);
            let reply = crate::dialog::agent_scenes::sample_reply();
            Ok(reply.to_string().into_bytes())
        }));
    });
    settle(&mut rt, 5);
    rt
}

fn element(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn has(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text == words))
}

/// The models the open picker lists, as a screen reader hears them, with
/// whether each is the one picked.
fn models(rt: &Runtime<App>) -> Vec<(String, bool)> {
    rt.accessibility_tree()
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::RadioButton)
        .filter_map(|(_, node)| {
            let label = node.label()?;
            label
                .contains("Subscription")
                .then(|| (label.to_owned(), node.toggled() == Some(Toggled::True)))
        })
        .collect()
}

fn chat_pane(rt: &Runtime<App>) -> u64 {
    let panes = rt.state.view_of(crate::state::FIRST).root.panes();
    let chat = panes.into_iter().find(|(_, shown)| shown.is_chat());
    chat.expect("the window shows a chat").0
}

fn picker_open(rt: &Runtime<App>) -> bool {
    matches!(*rt.state.windows.first().dialog, Some(Dialog::Model(_)))
}

/// The first line of the open picker, with nothing marked as in use or picked.
fn says_so_and_picks_nothing(rt: &Runtime<App>) {
    let line = element(rt, model::GONE);
    assert_eq!((line.role, line.label.as_deref()), ("status", Some(SURE)));
    let search = element(rt, model::SEARCH);
    assert!(
        line.rect[1] + line.rect[3] <= search.rect[1],
        "it stands first"
    );
    let models = models(rt);
    assert!(!models.is_empty(), "the list is there");
    for (label, picked) in models {
        assert!(!picked && !label.contains("in use"), "{label}");
    }
}

#[test]
fn the_label_says_that_the_model_cant_be_used_and_opens_the_picker() {
    enum By {
        Pointer,
        /// The label itself has the keyboard.
        Return,
        /// The chat's own key for the model.
        ChatKey,
    }
    for (size, by) in [
        ((1440., 900.), By::Pointer),
        ((980., 640.), By::Return),
        ((1440., 900.), By::ChatKey),
    ] {
        let mut rt = scene("chat-model-gone", size);
        let label = element(&rt, LABEL);
        assert_eq!((label.role, label.label.as_deref()), ("button", Some(SURE)));
        assert!(label.focusable, "Tab reaches it");
        assert!(has(&rt, NAME) && has(&rt, CANT));
        assert!(
            rect_of(&rt, "model-provider").is_none(),
            "its provider made way"
        );
        match by {
            By::Pointer => {
                click(&mut rt, label.rect);
                settle(&mut rt, 3);
            }
            By::Return => {
                rt.update(|_, tx| tx.focus(LABEL, true));
                settle(&mut rt, 2);
                assert_eq!(keyboard_at(&rt).as_deref(), Some(LABEL));
                press(&mut rt, Key::Enter);
            }
            By::ChatKey => {
                let pane = chat_pane(&rt);
                // By keyboard: after a click the letter goes into the message box.
                rt.update(|_, tx| tx.focus(pane_key(pane), true));
                settle(&mut rt, 2);
                press(&mut rt, Key::Text("m".into()));
            }
        }
        assert!(picker_open(&rt));
        says_so_and_picks_nothing(&rt);
        // The first line of the list takes the first press of Down.
        press(&mut rt, Key::Down);
        assert_eq!(models(&rt).iter().filter(|(_, picked)| *picked).count(), 1);
        assert!(crate::gate::take_attempted().is_empty(), "nothing was sent");
    }
}

#[test]
fn a_message_that_ended_for_its_model_offers_the_picker_and_a_look_only_window_sends_nothing() {
    for (name, reason) in [
        (
            "chat-model-gone-message",
            "No key or sign-in for OpenAI Platform is left on this computer.",
        ),
        (
            "chat-model-gone-message-retired",
            "GPT-6 Luna isn\u{2019}t available on this computer any more.",
        ),
    ] {
        let mut rt = scene(name, (1440., 900.));
        assert!(has(&rt, "Couldn\u{2019}t be sent"));
        assert!(has(&rt, reason), "{reason}");
        let labels: Vec<_> = ["retry", "choose-model", "edit", "delete"]
            .map(|does| element(&rt, &format!("sent-{does}-{SENT}")).label.unwrap())
            .into_iter()
            .map(|label| label.split(':').next().unwrap().to_owned())
            .collect();
        assert_eq!(labels, ["Send again", "Choose a model", "Edit", "Delete"]);
        assert!(has(&rt, "Choose a model\u{2026}"));

        let again = element(&rt, &format!("sent-retry-{SENT}")).rect;
        click(&mut rt, again);
        settle(&mut rt, 3);
        assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
        assert!(matches!(
            rt.state.data.outbox.sent_as(SENT).unwrap().state,
            SendState::ModelGone(_)
        ));

        // By pointer, then by the chat's ring and Enter.
        let choose = format!("sent-choose-model-{SENT}");
        let rect = element(&rt, &choose).rect;
        click(&mut rt, rect);
        settle(&mut rt, 3);
        assert!(picker_open(&rt));
        press(&mut rt, Key::Escape);
        assert!(!picker_open(&rt));
        let pane = chat_pane(&rt);
        let agent = rt.state.data.outbox.sent_as(SENT).unwrap().agent.clone();
        rt.update(|s, tx| {
            s.pick_chat_ring(tx.window_key(), pane, &agent, Some(choose.clone()));
            tx.focus(pane_key(pane), false);
        });
        settle(&mut rt, 3);
        press(&mut rt, Key::Enter);
        assert!(picker_open(&rt), "Enter on the ringed choice opens it");
        assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
    }
}

/// A message of another device and a run, both ended for the model, in the chat of a
/// Fonso on Studio. The name that the catalog has for the model comes later than the
/// chat, and takes the place of the one made from its id.
#[test]
fn what_another_device_sent_and_a_run_name_the_model_and_the_fonsos_computer() {
    use alfonso_chat::list::sample::Sample;
    use alfonso_core::wire::model_names::{self, ModelName};

    let mut rt = window_of((1440., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let key = ("broca".to_owned(), "ses_there".to_owned());
    let detail = json!({"class": "permanent", "provider": "anthropic", "model": "claude-opus-5-6"});
    let shown = agent.clone();
    rt.update(move |s, _| {
        s.windows.first_mut().gate.look_only();
        s.show_alone(shown.clone());
        s.data.scene_away(&shown, "Studio", true, &key);
        let mut sample = Sample::of_page(&json!({
            "messages": [{
                "messageId": "m-1", "ordinal": 1, "role": "user", "createdAtMs": 1_000,
                "parts": [{"type": "text", "text": "How many loaves?"}],
            }],
            "reachedStart": true,
            "lastRun": {
                "runId": "r-1", "state": "error", "reason": "error",
                "error": {
                    "class": "permanent", "providerCode": "provider_not_signed_in",
                    "detail": detail,
                },
            },
        }));
        let _ = sample.waits(&[json!({
            "id": "c-1", "kind": "person", "simple": true, "state": "refused",
            "content": {
                "text": "And yesterday?", "reason": "runner_refused",
                "runnerCode": "model_unknown", "detail": detail,
            },
        })]);
        s.data.hold_chat_list(&key, &sample);
    });
    settle(&mut rt, 5);
    assert!(has(
        &rt,
        "No answer: no key or sign-in for Anthropic is left on Studio."
    ));
    assert!(has(
        &rt,
        "Claude Opus 5.6 isn\u{2019}t available on Studio any more."
    ));

    rt.update(|s, _| {
        let id = model_names::id("claude-opus-5-6", Some("anthropic"));
        let name = ModelName {
            name: "Claude Opus 5.6 (preview)".into(),
            provider: None,
            variant: None,
        };
        s.data.model_names.insert(id, Some(name));
    });
    settle(&mut rt, 5);
    assert!(has(
        &rt,
        "Claude Opus 5.6 (preview) isn\u{2019}t available on Studio any more."
    ));
}

/// The list of models comes by itself for a chat in sight, once on a
/// connection, and again after a run that ended over its model. A list without
/// the model's provider makes the label say so, though no more than that.
#[test]
fn the_list_is_asked_for_once_and_again_after_an_end_over_the_model() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let mut rt = window_of((1440., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let asked: Rc<RefCell<Vec<Value>>> = Rc::default();
    let listed = Rc::new(RefCell::new(("openai-platform", "gpt-6-luna")));
    let (record, list) = (asked.clone(), listed.clone());
    let shown = agent.clone();
    rt.update(move |s, _| {
        s.show_alone(shown.clone());
        crate::chat::scenes::running_session(s, &shown);
        let details = alfonso_core::wire::details::Details {
            head: Some((
                "thalamus-harness".into(),
                alfonso_core::wire::head_model::Selection::plain("openai-platform", "gpt-6-luna"),
            )),
            runner_harness: Some("opencode2".into()),
            ..Default::default()
        };
        s.data.details.by_agent.insert(shown, details);
        s.data.model_lists.calls = Some(Box::new(move |op, params| {
            assert_eq!(op, Op::RoutingHeadChoices);
            record.borrow_mut().push(params);
            let (provider, model) = *list.borrow();
            Ok(json!({"result": {
                "catalog_version": "41", "runner_module": "thalamus-harness",
                "models": [{"provider": provider, "model": model, "service_tiers": ["standard"]}],
            }})
            .to_string()
            .into_bytes())
        }));
    });
    settle(&mut rt, 6);
    assert_eq!(
        *asked.borrow(),
        [json!({"runner_module": "thalamus-harness", "harness": "opencode2"})]
    );
    assert_eq!(rt.state.data.model_gone(&agent), None);
    assert!(!has(&rt, CANT));

    // A message ends over the model, and the list has its provider no more.
    *listed.borrow_mut() = ("anthropic", "claude-opus-5-5");
    let to = agent.clone();
    rt.update(move |s, _| {
        let mut sent = alfonso_core::wire::outbox::new_sent(
            &to,
            &("opencode2".into(), "ses_stop".into()),
            "Is it ready?".into(),
            Vec::new(),
            s.model.now,
            false,
            None,
        );
        let gone = json!({"end": "not_signed_in", "model": ["openai-platform", "gpt-6-luna"]});
        sent.state = SendState::ModelGone(serde_json::from_value(gone).unwrap());
        s.data.outbox.sent.push(sent);
    });
    settle(&mut rt, 6);
    assert_eq!(asked.borrow().len(), 2, "once more, and no more than that");
    assert_eq!(
        element(&rt, LABEL).label.as_deref(),
        Some(SURE),
        "the runner said why"
    );

    // The person deletes the message: the list alone doesn't tell why.
    rt.update(|s, _| s.data.outbox.sent.clear());
    settle(&mut rt, 4);
    assert_eq!(
        element(&rt, LABEL).label.as_deref(),
        Some("This model can\u{2019}t be used right now. Choose another one.")
    );
    settle(&mut rt, 30);
    assert_eq!(asked.borrow().len(), 2);

    // A working program alone cannot clear the message. Its return prompts
    // one read of the affected model list, and only that answer can clear it.
    let ready = |rt: &mut Runtime<App>, harness: &str| {
        use crate::dialog::harness_program::scenes::{READY, rows};
        rt.update(|s, _| {
            let now = crate::gate::now(s);
            let programs = &mut s.data.harness_programs.programs;
            programs.look_now();
            let ticket = programs.next_read(true, now).unwrap();
            let mut row = rows(READY).remove(0);
            assert!(row.ready());
            row.harness = harness.into();
            crate::source::harness_programs::read_answered(&mut s.data, ticket, Ok(vec![row]), now);
        });
        settle(rt, 6);
    };
    ready(&mut rt, "claude-code");
    assert_eq!(asked.borrow().len(), 2, "unrelated program");
    assert!(rt.state.data.model_gone(&agent).is_some());
    *listed.borrow_mut() = ("openai-platform", "gpt-6-luna");
    ready(&mut rt, "opencode");
    assert_eq!(asked.borrow().len(), 3);
    assert_eq!(rt.state.data.model_gone(&agent), None);
    ready(&mut rt, "opencode");
    assert_eq!(asked.borrow().len(), 3, "unchanged program");
}

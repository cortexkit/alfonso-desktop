//! The model under a quick session's message box: plain words where the
//! session's computer changes no model, and else the button that opens the
//! picker over the session. What the picker sends, what it says of a change
//! that didn't go through, when it closes, and that the words in the box
//! outlive all of it.
//!
//! The computers here answer a change with the row their list has, as
//! `described::model_changed` puts it, which a test of the reply's reader
//! compares with the recorded answer.

use alfonso_core::panes::model_dialog::{CHANGING, CHAT_LABEL, SESSION_COUNTS, SESSION_HINT, USE};
use alfonso_core::wire::quick_sessions::described;

use super::super::{focus, focused, press};
use super::*;
use crate::dialog::Dialog;
use crate::dialog::choose_model;
use crate::source::quick_sessions::chats::send::SEND;
use crate::source::quick_sessions::models::operation;
use crate::source::quick_sessions::recorders::{MODELS, personas_reply};
use crate::source::quick_sessions::tests::B;

/// The model's own key under the message box, and the operation that
/// changes it.
const LINE: &str = "model";
const SET: &str = "session.set_model";

/// Two models with efforts. The session starts with the first, and the other
/// has a faster level.
fn models(runner: &str) -> Value {
    let efforts = json!(["low", "medium", "high"]);
    json!({"result": {"catalog_version": "41", "runner_module": runner, "models": [
        {"provider": "example", "model": "example-model", "billing": "subscription",
            "variants": efforts, "service_tiers": ["standard"]},
        {"provider": "example", "model": "example-other", "billing": "subscription",
            "variants": efforts, "service_tiers": ["standard", "fast"]},
    ]}})
}

/// Studio's row with the model `model`.
fn row_with(model: &Value) -> Value {
    let mut row = row_of(Runner::ModelRunner.receipt(), A, "Studio", "qs_a");
    row["model"] = model.clone();
    row
}

/// The model and what is picked with it in these tests.
fn picked() -> Value {
    json!({"provider": "example", "model": "example-other", "variant": "low",
        "service_tier": "fast"})
}

/// Studio's session shown, whose computer says `says` of changing models.
fn showing(runner: Runner, says: Option<bool>) -> Chat {
    let (mut rig, a) = listed(runner);
    let mut personas = personas_reply();
    match says {
        Some(true) => described::changes_models(&mut personas["result"]),
        Some(false) => personas["result"]["set_model"] = json!(false),
        None => {}
    }
    a.script.always("session.personas", personas);
    a.script.always(MODELS, models("broca"));
    queue_chat(&a, runner, Archive::ChatV2);
    click_row(&mut rig.rt, A, "qs_a");
    let chat = shown(&rig).expect("the row's chat shows");
    rig.until("the chat's details", |rig| {
        rig.host().chats.details(&chat).is_some()
    });
    until_drawn(&mut rig, runner.reply());
    rig.until("the personas read", |_| a.script.persona_reads() == 1);
    rig.settle();
    a.take_captured();
    Chat { rig, a, chat }
}

/// [`showing`] on a computer that changes models, with words in the box, the
/// keyboard there.
fn writing() -> Chat {
    let mut shown = showing(Runner::ModelRunner, Some(true));
    type_words(&mut shown.rig.rt, &shown.chat, "One more thing");
    settle_gate(&mut shown.rig.rt);
    shown
}

/// The sentence of the recorded refusal of a change with `code`.
fn recorded_refusal(code: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/quick-sessions-v1.4/set-model.json");
    let recorded: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let refusals = recorded["refusals"].as_array().unwrap();
    let refusal = refusals
        .iter()
        .find(|refusal| refusal["reply"]["code"] == code)
        .expect("a recorded refusal");
    refusal["reply"]["message"].as_str().unwrap().to_owned()
}

fn open_in(rig: &Rig) -> bool {
    matches!(
        *rig.rt.state.windows.first().dialog,
        Some(Dialog::ChooseModel(_))
    )
}

/// What the line under the box says of the model.
fn line_says(rig: &Rig) -> String {
    element(&rig.rt, "model-words")
        .and_then(|words| words.text)
        .expect("the model's words")
}

/// Presses the model and waits for the picker's list.
#[track_caller]
fn opens(rig: &mut Rig) {
    click_key(&mut rig.rt, LINE);
    until_listed(rig);
}

#[track_caller]
fn until_listed(rig: &mut Rig) {
    assert!(open_in(rig), "the picker opens");
    rig.until("the picker's list", |rig| {
        choose_model::picked(&rig.rt.state, FIRST).is_some()
    });
    settle(&mut rig.rt, 2);
}

/// Picks the other model, its lowest effort and its faster level.
fn picks(rig: &mut Rig) {
    press(&mut rig.rt, Key::Down);
    assert_eq!(
        choose_model::picked(&rig.rt.state, FIRST).as_deref(),
        Some("Example Other")
    );
    click_key(&mut rig.rt, "model-effort-0");
    click_key(&mut rig.rt, "model-speed-1");
}

/// A press on Use this model, long after any press before it.
fn uses(rig: &mut Rig) {
    rig.rt.frame(1.);
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, choose_model::USE);
}

/// The changes `recorder` carried since last asked, by their params, and that
/// nothing else was written.
#[track_caller]
fn sent(recorder: &Recorder) -> Vec<Value> {
    writes(recorder)
        .into_iter()
        .map(|(method, params, _)| {
            assert_eq!(method, SET);
            params
        })
        .collect()
}

/// The words in the box are as they were, and the next key types on.
#[track_caller]
fn still_writing(rig: &mut Rig, chat: &QuickChatKey) {
    assert!(!open_in(rig), "the picker closed");
    assert_eq!(box_words(rig, chat).as_deref(), Some("One more thing"));
    press(&mut rig.rt, Key::Text("!".into()));
    assert_eq!(box_words(rig, chat).as_deref(), Some("One more thing!"));
}

#[test]
fn model_moment_a_quick_session_uses_its_own_cost_read_and_next_step_basis() {
    let Chat { mut rig, a, chat } = writing();
    running(&mut rig, &a, &chat, "quick-run");
    a.script.queue_made(
        "session.model_change_costs",
        json!({"result": {
            "id":"qs_a", "current":{"provider":"example","model":"example-model"},
            "model":picked(), "run_id":"quick-run", "ask":true, "basis":"quick-basis",
            "next_step":[{"code":"reasoning_lost"}], "next_run":[],
        }}),
    );
    a.script
        .queue_made(SET, described::model_changed(&row_with(&picked()), true));
    opens(&mut rig);
    picks(&mut rig);
    uses(&mut rig);
    rig.until("the cost and timing choices", |rig| {
        element(&rig.rt, "model-time-now").is_some()
    });
    assert!(sent(&a).is_empty());
    click_key(&mut rig.rt, "model-time-now");
    rig.until("the model chosen for the quick session", |rig| {
        !open_in(rig)
    });
    assert_eq!(
        sent(&a),
        [
            json!({"id":"qs_a","model":picked(),"model_from":"next_step","model_basis":"quick-basis"})
        ]
    );
    assert_eq!(box_words(&rig, &chat).as_deref(), Some("One more thing"));
}

#[test]
fn a_computer_that_changes_no_model_keeps_the_plain_words() {
    for says in [None, Some(false)] {
        let Chat { mut rig, a, .. } = showing(Runner::ModelRunner, says);
        let line = element(&rig.rt, LINE).expect("the model's line");
        assert_eq!(line.label, None, "{says:?}: no control");
        assert_eq!(line_says(&rig), "Example Model");
        click_key(&mut rig.rt, LINE);
        let pane = sheet(&rig.rt);
        focus(&mut rig.rt, &pane);
        press(&mut rig.rt, Key::Text("m".into()));
        assert!(!open_in(&rig), "{says:?}");
        assert!(!drawn_text(&rig.rt, "Model"), "{says:?}: no key is named");
        rig.settle();
        assert!(sent(&a).is_empty());
        assert_eq!(a.script.persona_reads(), 1, "asked once over a link");
    }
}

/// By pointer: exactly what was picked goes once, over the session's own
/// computer's link, and the line names it as soon as the answer comes.
#[test]
fn a_press_opens_the_picker_and_one_change_goes_with_effort_and_speed() {
    let Chat { mut rig, a, chat } = writing();
    let b = rig.pair("fb", B);
    b.script
        .set_rows(vec![crate::source::quick_sessions::recorders::row(
            B, "Desk", "qs_b",
        )]);
    rig.until("Desk's row listed", |rig| rig.rows(1, B) == ["qs_b"]);
    b.take_captured();
    crate::gate::take_authorized();

    let line = element(&rig.rt, LINE).unwrap();
    assert_eq!(line.label.as_deref(), Some(CHAT_LABEL));
    assert_eq!(
        SESSION_HINT,
        "The model for your next message. Press to change it."
    );
    opens(&mut rig);
    assert_eq!(
        choose_model::picked(&rig.rt.state, FIRST).as_deref(),
        Some("Example Model"),
        "the model the session has"
    );
    for words in [
        "Choose a model",
        "Model Runner on Studio",
        SESSION_COUNTS,
        USE,
        "In use",
    ] {
        assert!(drawn_text(&rig.rt, words), "{words:?} not drawn");
    }
    picks(&mut rig);
    assert!(sent(&a).is_empty(), "a pick sent something");
    assert_eq!(line_says(&rig), "Example Model");

    let answer = a.hold_next(SET);
    a.script
        .queue_made(SET, described::model_changed(&row_with(&picked()), true));
    uses(&mut rig);
    assert!(open_in(&rig), "it waits for the answer");
    assert!(drawn_text(&rig.rt, CHANGING));
    assert!(element(&rig.rt, choose_model::USE).unwrap().disabled);
    uses(&mut rig);
    focus(&mut rig.rt, crate::dialog::model::LIST);
    press(&mut rig.rt, Key::Enter);
    answer.send(()).unwrap();
    rig.until("the picker closed", |rig| !open_in(rig));
    settle(&mut rig.rt, 2);
    assert_eq!(line_says(&rig), "Example Other \u{b7} low \u{b7} fast");
    still_writing(&mut rig, &chat);
    assert_eq!(sent(&a), [json!({"id": "qs_a", "model": picked()})]);
    let model = serde_json::from_value(picked()).unwrap();
    assert_eq!(
        crate::gate::take_authorized(),
        [operation(&row_key(A, "qs_a"), &model)],
        "one press, one authorization"
    );
    assert!(writes(&b).is_empty(), "another computer was written to");
}

/// The same with no pointer: the chat's own key opens the picker, and so
/// does Return on the model; Return in the list sends the pick.
#[test]
fn the_keyboard_alone_opens_the_picker_and_changes_the_model() {
    let Chat { mut rig, a, .. } = showing(Runner::ModelRunner, Some(true));
    let sheet = sheet(&rig.rt);
    focus(&mut rig.rt, &sheet);
    assert!(drawn_text(&rig.rt, "Model"), "the status bar names the key");
    press(&mut rig.rt, Key::Text("m".into()));
    until_listed(&mut rig);
    press(&mut rig.rt, Key::Escape);
    assert!(!open_in(&rig));
    assert_eq!(focused(&rig.rt), Some(sheet));

    focus(&mut rig.rt, LINE);
    press(&mut rig.rt, Key::Enter);
    until_listed(&mut rig);
    press(&mut rig.rt, Key::Down);
    let plain = json!({"provider": "example", "model": "example-other"});
    a.script
        .queue_made(SET, described::model_changed(&row_with(&plain), true));
    settle_gate(&mut rig.rt);
    press(&mut rig.rt, Key::Enter);
    rig.until("the picker closed", |rig| !open_in(rig));
    settle(&mut rig.rt, 2);
    assert_eq!(sent(&a), [json!({"id": "qs_a", "model": plain})]);
    assert_eq!(line_says(&rig), "Example Other");
    assert_eq!(focused(&rig.rt).as_deref(), Some(LINE));
}

/// Its list is that of the session's own runner and harness, and the model
/// the session has already only closes the picker.
#[test]
fn the_sessions_own_runner_is_asked_and_its_own_model_only_closes() {
    for (runner, module, harness) in [
        (Runner::ModelRunner, "broca", "broca"),
        (Runner::OpenCode, "thalamus-harness", "opencode2"),
    ] {
        let Chat { mut rig, a, .. } = showing(runner, Some(true));
        a.script.always(MODELS, models(module));
        opens(&mut rig);
        let asked: Vec<Value> = a
            .take_captured()
            .into_iter()
            .map(|got| serde_json::from_slice::<Value>(&got.body).unwrap())
            .filter(|body| body["method"] == MODELS || body["method"] == "enumerate")
            .map(|body| body["params"].clone())
            .collect();
        assert_eq!(
            asked,
            [json!({"runner_module": module, "harness": harness})]
        );
        uses(&mut rig);
        assert!(!open_in(&rig));
        rig.settle();
        assert!(sent(&a).is_empty());
    }
}

#[test]
fn a_refusal_stays_in_the_picker_and_keeps_the_old_model() {
    let Chat { mut rig, a, chat } = writing();
    // Pi, one of the programs that run sessions, refuses with this sentence
    // while it isn't running.
    let said = recorded_refusal("host_unavailable");
    a.script
        .queue_refused(SET, json!({"code": "host_unavailable", "message": said}));
    opens(&mut rig);
    picks(&mut rig);
    uses(&mut rig);
    until_drawn(&mut rig, &said);
    assert!(open_in(&rig));
    assert_eq!(line_says(&rig), "Example Model");
    assert_eq!(sent(&a).len(), 1);
    rig.settle();
    assert!(sent(&a).is_empty(), "it went again by itself");
    // The pick stands, for another press.
    a.script
        .queue_made(SET, described::model_changed(&row_with(&picked()), true));
    uses(&mut rig);
    rig.until("the picker closed", |rig| !open_in(rig));
    settle(&mut rig.rt, 2);
    assert_eq!(sent(&a), [json!({"id": "qs_a", "model": picked()})]);
    assert_eq!(line_says(&rig), "Example Other \u{b7} low \u{b7} fast");
    still_writing(&mut rig, &chat);
}

/// Without a clear answer the session's row is read once more, and decides
/// between closing and saying that the old model stands. Nothing goes again.
#[test]
fn an_unclear_answer_reads_the_row_and_sends_nothing() {
    for changed in [false, true] {
        for lost in [false, true] {
            let Chat { mut rig, a, chat } = writing();
            opens(&mut rig);
            picks(&mut rig);
            if lost {
                a.lose_next(SET);
            } else {
                a.script.queue_refused(
                    SET,
                    json!({"code": "session_store_unavailable", "message": "Not saved."}),
                );
            }
            if changed {
                a.script.set_rows(vec![row_with(&picked())]);
            }
            let lists = a.script.lists();
            uses(&mut rig);
            if changed {
                rig.until("the picker closed", |rig| !open_in(rig));
                settle(&mut rig.rt, 2);
                assert_eq!(line_says(&rig), "Example Other \u{b7} low \u{b7} fast");
                still_writing(&mut rig, &chat);
            } else {
                until_drawn(
                    &mut rig,
                    "Studio didn\u{2019}t answer clearly, and the session still has its old model. Press Use this model to try again.",
                );
                assert!(open_in(&rig));
                assert_eq!(line_says(&rig), "Example Model");
            }
            rig.settle();
            assert_eq!(a.script.lists(), lists + 1, "one read");
            assert_eq!(sent(&a).len(), 1, "changed {changed}, lost {lost}");
        }
    }
}

/// While the computer itself doesn't know whether a change arrived, the picker
/// says so and the session's line keeps its model. Once the computer finds the
/// change there, the line follows and the picker closes. Nothing goes again.
#[test]
fn an_unconfirmed_change_stands_until_the_computer_finds_it() {
    const SAID: &str = "It isn't known yet whether the change arrived. The next answer may already come from the new model. Look again in a minute.";
    let Chat { mut rig, a, chat } = writing();
    opens(&mut rig);
    picks(&mut rig);
    a.script
        .queue_refused(SET, json!({"code": "change_unconfirmed", "message": SAID}));
    uses(&mut rig);
    until_drawn(&mut rig, SAID);
    assert!(open_in(&rig));
    assert_eq!(line_says(&rig), "Example Model");
    a.script.set_rows(vec![row_with(&picked())]);
    a.notice(&json!({"version": 1, "changed": ["qs_a"]}));
    rig.until("the picker closed", |rig| !open_in(rig));
    settle(&mut rig.rt, 2);
    assert_eq!(line_says(&rig), "Example Other \u{b7} low \u{b7} fast");
    still_writing(&mut rig, &chat);
    assert_eq!(sent(&a).len(), 1);
}

/// The picker is the session's as it was opened: it closes with nothing sent
/// once the session is deleted, the window leaves it, or its computer comes
/// back over another link.
#[test]
fn the_picker_closes_when_its_session_goes() {
    for gone in ["deleted", "left", "relinked"] {
        let Chat { mut rig, a, .. } = writing();
        opens(&mut rig);
        picks(&mut rig);
        match gone {
            "deleted" => {
                a.script.set_rows(vec![]);
                a.notice(&json!({"version": 1, "deleted": ["qs_a"]}));
            }
            "left" => {
                rig.rt.update(|s, _| area::back(s, FIRST));
            }
            _ => {
                let again = Recorder::new();
                again.script.set_rows(vec![row_of(
                    Runner::ModelRunner.receipt(),
                    A,
                    "Studio",
                    "qs_a",
                )]);
                rig.link("fa", Some(&again));
                rig.ready_again(A, &again);
            }
        }
        rig.until("the picker closed", |rig| !open_in(rig));
        rig.settle();
        assert!(sent(&a).is_empty(), "{gone}");
    }
}

/// Another window or app changes the session's model: the row that says so is
/// the same session's still, so the box keeps its words and can send them.
#[test]
fn a_model_changed_elsewhere_leaves_the_box_and_its_words() {
    let Chat { mut rig, a, chat } = writing();
    a.script.set_rows(vec![row_with(&picked())]);
    a.notice(&json!({"version": 1, "changed": ["qs_a"]}));
    rig.until("the new model named", |rig| {
        line_says(rig) == "Example Other \u{b7} low \u{b7} fast"
    });
    rig.settle();
    still_writing(&mut rig, &chat);
    let window = rig.rt.state.windows.first();
    let look = window.quick_look.as_ref().unwrap();
    assert!(look.proved && !look.away && !look.gone);
    assert!(!look.chat.draft_only, "the box was locked");
    assert!(!element(&rig.rt, SEND).expect("Send").disabled);
    assert_eq!(
        element(&rig.rt, LINE).unwrap().label.as_deref(),
        Some(CHAT_LABEL)
    );
}

/// A window a script drives opens the picker, and sends nothing.
#[test]
fn a_look_only_window_changes_no_model() {
    let Chat { mut rig, a, .. } = writing();
    opens(&mut rig);
    picks(&mut rig);
    rig.rt.frame(1.);
    settle_gate(&mut rig.rt);
    rig.rt.update(|s, _| s.windows.first_mut().gate.look_only());
    click_key(&mut rig.rt, choose_model::USE);
    rig.settle();
    assert!(sent(&a).is_empty());
    assert_eq!(line_says(&rig), "Example Model");
}

//! The preview in a window: what each state shows, the requests it sends and
//! that it sends nothing else, the keyboard reaching every control, and presses
//! and answers that reach a preview or an editor opened again since.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::panes::persona_authoring::{OpeningToken, Side};
use alfonso_core::panes::persona_template::preview::{
    AVAILABLE, Against, BACK, CHECK_OPTION, CHOOSE_FONSO, COMPARE, DONE, NOT_AVAILABLE_YET,
    NOT_KNOWN, NOTE, PARTS, PREVIEW, PROBLEM_TITLE, SAMPLE_SETUP, SAMPLE_SETUP_BUTTON,
    SETTINGS_NOTE, SETTINGS_TITLE, Setting, Subject, UNAVAILABLE, USE_VALUES_FROM,
};
use alfonso_core::wire::Op;
use alfonso_core::wire::persona_authoring::preview::AgentId;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::source::stand_in;
use super::{Opened, View, error, key, pair, settings};
use crate::dialog::Dialog;
use crate::dialog::persona_editor::Opened as Editor;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::settle;
use crate::state::{App, FIRST, WindowId};

mod pending;

const SIZE: (f32, f32) = (1280., 800.);
const EXAMPLE: &str = "Include an example for each finding.";
const WEB_SEARCH: &str = "Check version numbers with web search.";

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
}

/// Whether a piece of text that holds `words` shows under key `key`.
fn holds(rt: &Runtime<App>, key: &str, words: &str) -> bool {
    let inside = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting);
    let Some(inside) = inside else {
        return false;
    };
    let [x, y, w, h] = inside.visible;
    // Whole inside the box: the editor's own text, drawn under the
    // preview, is wider than a side.
    rt.elements().iter().any(|element| {
        let [ex, ey, ew, eh] = element.visible;
        !element.exiting
            && element
                .text
                .as_deref()
                .is_some_and(|text| text.contains(words))
            && ex >= x
            && ex + ew <= x + w + 0.5
            && ey >= y
            && ey + eh <= y + h + 0.5
    })
}

fn disabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.exiting && element.disabled)
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn focus(rt: &mut Runtime<App>, control: String) {
    rt.update(move |_, tx| crate::ui::focus(tx, control));
    settle(rt, 2);
}

fn no_menu(rt: &Runtime<App>) -> bool {
    rt.state.windows.first().menu.is_none()
}

fn close_menu(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.get_mut(FIRST).menu = None);
    settle(rt, 2);
}

fn editor(rt: &Runtime<App>) -> &Editor {
    let window = rt.state.windows.first();
    window
        .dialog
        .iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::PersonaEditor(opened) => Some(&**opened),
            _ => None,
        })
        .expect("the editor is open")
}

fn token(rt: &Runtime<App>) -> OpeningToken {
    editor(rt).token()
}

fn window(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

fn preview(rt: &Runtime<App>) -> Option<&Opened> {
    match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::PersonaPreview(opened)) => Some(opened),
        _ => None,
    }
}

fn serial(rt: &Runtime<App>) -> u64 {
    preview(rt).expect("the preview is open").serial()
}

/// The requests a test's stand-in for the connection was given.
type Sent = Rc<RefCell<Vec<(Op, Value)>>>;

/// Answers every `persona.preview` with `answer(params)`, and records
/// what was sent.
fn answering(rt: &mut Runtime<App>, answer: fn(&Value) -> Vec<u8>) -> Sent {
    let sent: Sent = Rc::default();
    let record = sent.clone();
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            // The editor's own read of what its lists name and offer is
            // answered apart, unrecorded: these tests are about previews.
            if op == Op::CoreAgentConfiguration {
                return Err(subc_client_rs::CallError::OutcomeUnknown(
                    "not this test's".into(),
                ));
            }
            record.borrow_mut().push((op, params.clone()));
            Ok(answer(&params))
        }));
    });
    sent
}

/// A service default deliberately unlike the scene's, so the first
/// comparison can't pass by sending the example pictured in Settings.
fn setup_answer(bytes: Vec<u8>, tools: Value) -> Vec<u8> {
    let mut reply: Value = serde_json::from_slice(&bytes).unwrap();
    let result = &mut reply["result"];
    result["context_source"] = json!({"kind":"default"});
    result["context"] = json!({"model":{"id":"example-model"}, "tools":tools});
    result["context_keys"]["tools"] = json!({});
    serde_json::to_vec(&reply).unwrap()
}

/// The service's answer for the created Reviewer, which has no options:
/// with web search available, it says so.
fn tool_answer(params: &Value) -> Vec<u8> {
    if params.get("context").is_none() {
        return setup_answer(
            stand_in(&[], Some("Review the changes."), Value::Null),
            json!({"web_search":false}),
        );
    }
    let available = params["context"]["tools"]["web_search"] == json!(true);
    let text = if available {
        format!("Review the changes.\n\n{WEB_SEARCH}")
    } else {
        "Review the changes.".to_owned()
    };
    stand_in(&[], Some(&text), Value::Null)
}

/// The created Reviewer's editor with its instructions written, and the
/// preview opened from it.
fn created_preview(rt: &mut Runtime<App>) {
    let (window, token) = (window(rt), token(rt));
    rt.update(move |s, _| {
        if let Some(editor) = crate::dialog::persona_editor::held_mut(s, window, token) {
            editor
                .instructions
                .type_for_scene("Review the changes.", 0..0);
        }
        super::open(s, window, token, "Preview".into(), String::new());
    });
    settle(rt, 3);
}

// --- Sample states ---

/// The option pair shows that only the chosen value includes the sentence,
/// marked on its side, and nothing was sent from the scene.
#[test]
fn the_option_pair_shows_only_the_chosen_value_includes_the_sentence() {
    let rt = scene("persona-editor-preview", SIZE);
    for words in [
        "Preview Reviewer\u{2019}s instructions",
        COMPARE,
        "Answer length",
        SAMPLE_SETUP_BUTTON,
        "Brief",
        "Detailed",
        NOTE,
        DONE,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let serial = serial(&rt);
    assert!(holds(&rt, &key(serial, "right-instructions"), EXAMPLE));
    assert!(!holds(&rt, &key(serial, "left-instructions"), EXAMPLE));
    assert!(holds(
        &rt,
        &key(serial, "left-instructions"),
        "Review the proposed changes"
    ));
    assert!(rt.state.data.agent_dialogs.replies.is_empty());
    assert!(editor(&rt).served.is_some(), "the answer serves the inputs");
}

/// The tool pair previews the same draft with and without the tool, and
/// changes none of the persona's tools.
#[test]
fn the_tool_pair_compares_one_tool_and_changes_no_tool() {
    let rt = scene("persona-editor-tool-preview", SIZE);
    for words in ["Tool \u{b7} Web search", UNAVAILABLE, AVAILABLE] {
        assert!(shows(&rt, words), "{words}");
    }
    let serial = serial(&rt);
    assert!(holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH));
    assert!(!holds(&rt, &key(serial, "left-instructions"), WEB_SEARCH));
    let (body, _) = crate::dialog::persona_lists::reviewer_sample();
    assert_eq!(
        editor(&rt).lists.capabilities(),
        Some(&body.capabilities[..])
    );
}

/// Preview settings show the sample setup's values and the unavailable parts.
#[test]
fn preview_settings_show_the_sample_setup() {
    let rt = scene("persona-editor-context", SIZE);
    for words in [
        SETTINGS_TITLE,
        USE_VALUES_FROM,
        SAMPLE_SETUP,
        CHOOSE_FONSO,
        "Provider",
        "openai",
        "Model",
        "gpt-6.2-sol",
        "Effort",
        "xhigh",
        "Harness",
        "opencode2",
        SETTINGS_NOTE,
        BACK,
        PREVIEW,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let serial = serial(&rt);
    for part in PARTS {
        assert!(disabled(&rt, &key(serial, part)), "{part}");
        assert!(shows(&rt, part), "{part}");
    }
    let labelled = rt.elements().into_iter().any(|element| {
        element.label.as_deref() == Some(&format!("{}, {NOT_AVAILABLE_YET}", PARTS[0]))
    });
    assert!(labelled);
}

/// A template problem points to its line, shows no earlier preview, and
/// Back to line puts the caret there with the draft unchanged.
#[test]
fn a_template_problem_points_to_its_line_and_changes_nothing() {
    let mut rt = scene("persona-editor-template-error", SIZE);
    for words in [
        PROBLEM_TITLE,
        "The option \u{201c}lenght\u{201d} isn\u{2019}t defined.",
        "Line 7",
        "{% if options.lenght == \"detailed\" %}",
        CHECK_OPTION,
        "Back to line 7",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(!shows(&rt, "Brief") && !shows(&rt, "Detailed"));
    let before = editor(&rt).instructions.rules.text().unwrap().to_owned();
    let (window, token, serial) = (window(&rt), token(&rt), serial(&rt));
    rt.update(move |s, tx| error::back_as_drawn(s, window, token, serial, 7, tx));
    settle(&mut rt, 3);
    assert!(preview(&rt).is_none(), "Back to line closes the problem");
    let editor = editor(&rt);
    assert_eq!(editor.instructions.rules.text().unwrap(), before);
    let line = before
        .lines()
        .take(6)
        .map(|line| line.len() + 1)
        .sum::<usize>();
    assert_eq!(editor.instructions.selection(), line..line);
    assert_eq!(
        focused(&rt),
        Some(crate::dialog::persona_instructions::field_key(token))
    );
}

// --- What is sent -----------------------------------------------------------------

/// An edit whose parts aren't read yet previews nothing and says why.
#[test]
fn an_edit_not_read_sends_nothing() {
    let mut rt = scene("persona-editor-instructions", SIZE);
    let sent = answering(&mut rt, tool_answer);
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, _| super::open(s, window, token, "Preview".into(), String::new()));
    settle(&mut rt, 3);
    assert!(sent.borrow().is_empty());
    assert_eq!(preview(&rt).unwrap().said(), Some(NOT_KNOWN));
    assert!(shows(&rt, NOT_KNOWN));
}

/// The first read renders the service default. The two comparisons reuse
/// that exact answer, changing only one tool.
#[test]
fn a_pair_sends_two_previews_that_differ_in_one_tool() {
    let mut rt = scene("persona-editor-created", SIZE);
    let sent = answering(&mut rt, tool_answer);
    created_preview(&mut rt);
    let sent = sent.borrow();
    assert_eq!(sent.len(), 3);
    assert!(sent.iter().all(|(op, _)| *op == Op::CorePersonaPreview));
    assert!(sent[0].1.get("context").is_none());
    assert!(sent[0].1.get("agent_id").is_none());
    let (mut left, mut right) = (sent[1].1.clone(), sent[2].1.clone());
    assert_eq!(
        left["context"],
        json!({"model":{"id":"example-model"}, "tools":{"web_search":false}})
    );
    assert_eq!(left["context"]["tools"]["web_search"], json!(false));
    assert_eq!(right["context"]["tools"]["web_search"], json!(true));
    left["context"]["tools"]["web_search"] = json!(true);
    right["context"]["tools"]["web_search"] = json!(true);
    assert_eq!(left, right, "the two differ in the tool alone");
    assert!(left.get("option_values").is_none());
    let serial = serial(&rt);
    assert!(holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH));
    assert!(!holds(&rt, &key(serial, "left-instructions"), WEB_SEARCH));
    assert!(editor(&rt).served.is_some());
}

#[test]
fn a_default_without_tools_or_options_needs_just_one_read() {
    let mut rt = scene("persona-editor-created", SIZE);
    let sent = answering(&mut rt, |_| {
        setup_answer(
            stand_in(&[], Some("Rendered once."), Value::Null),
            json!({}),
        )
    });
    created_preview(&mut rt);
    assert_eq!(sent.borrow().len(), 1);
    assert!(sent.borrow()[0].1.get("context").is_none());
    assert!(preview(&rt).unwrap().pair().is_none());
    assert!(holds(
        &rt,
        &key(serial(&rt), "single-instructions"),
        "Rendered once."
    ));
    assert_eq!(
        preview(&rt).unwrap().setup().sample.members()["model"]["id"],
        "example-model"
    );
}

#[test]
fn a_missing_default_never_uses_the_scene_or_opens_its_settings() {
    let mut rt = scene("persona-editor-created", SIZE);
    let sent = answering(&mut rt, |_| {
        stand_in(&[], Some("Wrong source"), Value::Null)
    });
    created_preview(&mut rt);
    assert_eq!(sent.borrow().len(), 1);
    assert!(!shows(&rt, "Wrong source"));
    assert!(shows(
        &rt,
        alfonso_core::panes::persona_template::preview::FAILED
    ));
    let (window, token, serial) = (window(&rt), token(&rt), serial(&rt));
    assert!(disabled(&rt, &key(serial, "sample-setup")));
    rt.update(move |s, _| pair::open_settings_as_drawn(s, window, token, serial));
    assert!(matches!(preview(&rt).unwrap().view(), View::Preview));
    let retry = answering(&mut rt, tool_answer);
    rt.update(move |s, _| pair::again_as_drawn(s, window, token, serial));
    settle(&mut rt, 3);
    assert_eq!(retry.borrow().len(), 3);
    assert!(retry.borrow()[0].1.get("context").is_none());
    assert!(holds(&rt, &key(serial, "right-instructions"), WEB_SEARCH));
}

/// A named Fonso's own setup is read with one preview, never compared,
/// and nothing but the preview is sent.
#[test]
fn a_named_fonso_is_previewed_once_and_only_read() {
    let mut rt = scene("persona-editor-created", SIZE);
    let sent = answering(&mut rt, |params| {
        if params.get("agent_id").is_none() {
            return setup_answer(stand_in(&[], Some("Sample."), Value::Null), json!({}));
        }
        let mut reply: Value =
            serde_json::from_slice(&stand_in(&[], Some("Hi."), Value::Null)).unwrap();
        reply["result"]["context_source"] =
            json!({"kind": "agent", "agent_id": params["agent_id"].clone()});
        serde_json::to_vec(&reply).unwrap()
    });
    created_preview(&mut rt);
    sent.borrow_mut().clear();
    let (window, token, serial) = (window(&rt), token(&rt), serial(&rt));
    let id = rt.state.model.agents[0].id.clone();
    rt.update(move |s, _| {
        pair::open_settings_as_drawn(s, window, token, serial);
        let against = Against::Fonso {
            id: AgentId::new(&id).unwrap(),
            name: "Mira".into(),
        };
        settings::pick_against_as_drawn(s, window, token, serial, against);
        settings::apply_as_drawn(s, window, token, serial);
    });
    settle(&mut rt, 3);
    let sent = sent.borrow();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, Op::CorePersonaPreview);
    assert!(sent[0].1.get("context").is_none());
    assert_eq!(sent[0].1["agent_id"], json!(rt.state.model.agents[0].id));
    assert!(preview(&rt).unwrap().pair().is_none());
    assert!(holds(&rt, &key(serial, "single-instructions"), "Hi."));
}

/// An answer that comes back after its preview closed is dropped.
#[test]
fn an_answer_after_the_preview_closed_is_dropped() {
    let mut rt = scene("persona-editor-created", SIZE);
    let _sent = answering(&mut rt, tool_answer);
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, tx| {
        if let Some(editor) = crate::dialog::persona_editor::held_mut(s, window, token) {
            editor
                .instructions
                .type_for_scene("Review the changes.", 0..0);
        }
        super::open(s, window, token, "Preview".into(), String::new());
        crate::dialog::close(s, tx);
    });
    settle(&mut rt, 3);
    assert!(rt.state.data.agent_dialogs.replies.is_empty());
    assert!(editor(&rt).opening.shown_preview().is_none());
    assert!(editor(&rt).served.is_none());
}

/// Picking the other choice on one side swaps the sides and asks again.
#[test]
fn picking_a_side_asks_again() {
    let mut rt = scene("persona-editor-created", SIZE);
    let sent = answering(&mut rt, |params| {
        let detailed = params["option_values"]["length"] == json!("detailed");
        let own = [crate::dialog::persona_options::answer_length()];
        if params.get("context").is_none() {
            return setup_answer(stand_in(&own, Some("Short."), Value::Null), json!({}));
        }
        stand_in(
            &own,
            Some(if detailed { "Long." } else { "Short." }),
            Value::Null,
        )
    });
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, _| {
        if let Some(editor) = crate::dialog::persona_editor::held_mut(s, window, token) {
            let option = crate::dialog::persona_options::answer_length();
            let mut form = alfonso_core::panes::persona_template::options::Form::new();
            form.set_title(&option.title);
            form.set_id(&option.id);
            for (at, value) in option.values.iter().enumerate() {
                form.set_choice_title(at, &value.title);
                form.set_choice_id(at, &value.id);
            }
            editor.options.apply(&form).unwrap();
        }
    });
    created_preview(&mut rt);
    assert_eq!(sent.borrow().len(), 3);
    assert_eq!(sent.borrow()[1].1["context"], sent.borrow()[2].1["context"]);
    assert_eq!(
        sent.borrow()[1].1["context"]["model"]["id"],
        "example-model"
    );
    let serial = serial(&rt);
    assert!(holds(&rt, &key(serial, "left-instructions"), "Short."));
    rt.update(move |s, _| {
        pair::pick_side_as_drawn(
            s,
            window,
            token,
            serial,
            Side::Left,
            Some("detailed".into()),
        )
    });
    settle(&mut rt, 3);
    assert_eq!(sent.borrow().len(), 5);
    assert_eq!(
        sent.borrow()[3].1["option_values"],
        json!({"length": "detailed"})
    );
    assert!(holds(&rt, &key(serial, "left-instructions"), "Long."));
    assert!(holds(&rt, &key(serial, "right-instructions"), "Short."));
}

// --- The keyboard ------------------------------------------------------------------

/// Return opens Compare's and each side's picker, and Sample setup….
#[test]
fn the_keyboard_opens_compare_the_sides_and_sample_setup() {
    let mut rt = scene("persona-editor-preview", SIZE);
    let serial = serial(&rt);
    for control in ["compare", "left", "right"] {
        focus(&mut rt, key(serial, control));
        press(&mut rt, Key::Enter);
        assert!(!no_menu(&rt), "{control}");
        close_menu(&mut rt);
    }
    focus(&mut rt, key(serial, "sample-setup"));
    press(&mut rt, Key::Enter);
    assert!(matches!(preview(&rt).unwrap().view(), View::Settings(_)));
}

/// Return opens each of Preview settings' pickers, and Back and Preview
/// act from the keyboard.
#[test]
fn the_keyboard_reaches_each_preview_setting() {
    let mut rt = scene("persona-editor-context", SIZE);
    let serial = serial(&rt);
    for control in ["against", "provider", "model", "effort", "harness"] {
        focus(&mut rt, key(serial, control));
        press(&mut rt, Key::Enter);
        assert!(!no_menu(&rt), "{control}");
        close_menu(&mut rt);
    }
    focus(&mut rt, key(serial, "back"));
    press(&mut rt, Key::Enter);
    assert!(matches!(preview(&rt).unwrap().view(), View::Preview));
    focus(&mut rt, key(serial, "done"));
    press(&mut rt, Key::Enter);
    assert!(preview(&rt).is_none(), "Done closes the preview");
}

/// Return on Back to line closes the problem and leaves the keyboard in
/// the instructions.
#[test]
fn the_keyboard_goes_back_to_the_line() {
    let mut rt = scene("persona-editor-template-error", SIZE);
    let (serial, token) = (serial(&rt), token(&rt));
    focus(&mut rt, key(serial, "back-to-line"));
    press(&mut rt, Key::Enter);
    assert!(preview(&rt).is_none());
    assert_eq!(
        focused(&rt),
        Some(crate::dialog::persona_instructions::field_key(token))
    );
}

// --- Presses drawn for an earlier preview or editor ------------------------------------

/// The preview's scene opened again over the window: a new editor and a
/// new preview, and the earlier ones' token and number.
fn reopened(rt: &mut Runtime<App>, name: &str) -> (OpeningToken, u64) {
    let earlier = (token(rt), serial(rt));
    let again = crate::dialog::persona_editor::scenes::SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .map(|(_, scene)| *scene)
        .unwrap();
    rt.update(move |s, _| again(s));
    settle(rt, 2);
    assert_ne!(earlier.0, token(rt));
    assert_ne!(earlier.1, serial(rt));
    earlier
}

/// Every press in the preview acts only on the preview and editor it was
/// drawn for.
#[test]
fn preview_presses_drawn_for_an_earlier_preview_change_nothing() {
    let name = "persona-editor-preview";
    let mut rt = scene(name, SIZE);
    let (earlier, old) = reopened(&mut rt, name);
    let (window, now, serial) = (window(&rt), token(&rt), serial(&rt));
    let pair = |rt: &Runtime<App>| preview(rt).unwrap().pair().cloned();
    let held = pair(&rt);
    let tool = Subject::Tool {
        key: "web_search".into(),
    };
    for (token, number) in [(earlier, old), (now, old), (earlier, serial)] {
        let subject = tool.clone();
        rt.update(move |s, tx| {
            pair::pick_subject_as_drawn(s, window, token, number, subject);
            pair::pick_side_as_drawn(
                s,
                window,
                token,
                number,
                Side::Left,
                Some("detailed".into()),
            );
            pair::again_as_drawn(s, window, token, number);
            pair::open_compare_as_drawn(s, window, token, number, tx);
            pair::open_settings_as_drawn(s, window, token, number);
        });
        settle(&mut rt, 2);
        assert_eq!(pair(&rt), held);
        assert!(no_menu(&rt));
        assert!(matches!(preview(&rt).unwrap().view(), View::Preview));
    }
    // Drawn for this preview, the same presses act.
    rt.update(move |s, _| pair::pick_subject_as_drawn(s, window, now, serial, tool));
    settle(&mut rt, 2);
    assert_ne!(pair(&rt), held);
}

/// Every press in Preview settings acts only on the preview it was drawn
/// for.
#[test]
fn settings_presses_drawn_for_an_earlier_preview_change_nothing() {
    let name = "persona-editor-context";
    let mut rt = scene(name, SIZE);
    let (earlier, old) = reopened(&mut rt, name);
    let (window, now, serial) = (window(&rt), token(&rt), serial(&rt));
    let form = |rt: &Runtime<App>| match preview(rt).unwrap().view() {
        View::Settings(setup) => Some((**setup).clone()),
        _ => None,
    };
    let held = form(&rt);
    assert!(held.is_some());
    let fonso = Against::Fonso {
        id: AgentId::new("mira").unwrap(),
        name: "Mira".into(),
    };
    for (token, number) in [(earlier, old), (now, old), (earlier, serial)] {
        let against = fonso.clone();
        rt.update(move |s, _| {
            settings::pick_against_as_drawn(s, window, token, number, against);
            settings::set_as_drawn(s, window, token, number, Setting::Effort, "low");
            settings::apply_as_drawn(s, window, token, number);
            settings::back_as_drawn(s, window, token, number);
        });
        settle(&mut rt, 2);
        assert_eq!(form(&rt), held);
        assert_eq!(preview(&rt).unwrap().setup(), &held.clone().unwrap());
    }
    rt.update(move |s, _| settings::set_as_drawn(s, window, now, serial, Setting::Effort, "low"));
    settle(&mut rt, 2);
    assert_ne!(form(&rt), held);
}

/// Back to line drawn for an earlier preview or editor moves nothing.
#[test]
fn back_to_line_drawn_for_an_earlier_preview_changes_nothing() {
    let name = "persona-editor-template-error";
    let mut rt = scene(name, SIZE);
    let (earlier, old) = reopened(&mut rt, name);
    let (window, now, serial) = (window(&rt), token(&rt), serial(&rt));
    for (token, number) in [(earlier, old), (now, old), (earlier, serial)] {
        rt.update(move |s, tx| error::back_as_drawn(s, window, token, number, 7, tx));
        settle(&mut rt, 2);
        assert!(matches!(preview(&rt).unwrap().view(), View::Problem(_)));
    }
}

// --- Pictures for design-check ------------------------------------------------------

/// Draws the preview, tool-preview, context and template-error states at each
/// of these sizes into `$PERSONA_PICTURES/<state>-<width>`: the picture as PNG,
/// and as JSON the words and box, in points, of each piece of text, for a
/// script to make design-check's frames from. The instructions' text field and
/// each side's instructions are listed with their line height. Then long words
/// in every place a name goes, at the narrowest size, to look at. Run by hand,
/// on a computer with a graphics device.
#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn picture_each_preview_state() {
    use crate::screen_tests::gpu::Pictures;
    use crate::screen_tests::window_at_scale;

    const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
    const SCALE: f32 = 2.;
    let dir = std::path::PathBuf::from(
        std::env::var_os("PERSONA_PICTURES").expect("PERSONA_PICTURES names a folder"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let scene_named = |state: &str| {
        crate::dialog::persona_editor::scenes::SCENES
            .iter()
            .find(|(name, _)| *name == format!("persona-editor-{state}"))
            .map(|(_, scene)| *scene)
            .unwrap()
    };
    let write = |rt: &mut Runtime<App>, pictures: &mut Pictures, name: &str, size: (f32, f32)| {
        let rgba = pictures.capture(rt);
        rune::render::write_png(
            &dir.join(format!("{name}.png")),
            (size.0 * SCALE) as u32,
            (size.1 * SCALE) as u32,
            &rgba,
        )
        .unwrap();
    };
    for (width, height) in SIZES {
        let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
        for state in ["preview", "tool-preview", "context", "template-error"] {
            let scene = scene_named(state);
            let mut rt = window_at_scale((width, height), SCALE);
            rt.update(|s, _| scene(s));
            settle(&mut rt, 4);
            let name = format!("{state}-{width}");
            write(&mut rt, &mut pictures, &name, (width, height));
            let field = format!("persona-instructions-{}-text", token(&rt).0);
            let words: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|element| !element.exiting)
                .filter_map(|element| {
                    let text = element.text.clone()?;
                    let [x, y, w, h] = element.visible;
                    let key = element.key.as_deref().unwrap_or_default();
                    let line = if key == field {
                        Some(22.)
                    } else if key.starts_with("persona-preview-") && key.ends_with("-text") {
                        Some(21.)
                    } else {
                        None
                    };
                    (w > 0. && h > 0.).then(
                        || json!({"text": text, "x": x, "y": y, "w": w, "h": h, "line": line}),
                    )
                })
                .collect();
            std::fs::write(
                dir.join(format!("{name}.json")),
                serde_json::to_vec_pretty(&json!({
                    "width": width, "height": height, "scale": SCALE, "words": words,
                }))
                .unwrap(),
            )
            .unwrap();
        }
    }

    // Long words in every place a name goes, at the narrowest size: an
    // option and its choices in Compare and on each side, and a Fonso's
    // name in Use values from.
    let (width, height) = SIZES[0];
    let long = |what: &str| {
        format!("{what} with a remarkably long name that keeps going well past its row")
    };
    let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
    for state in ["preview", "context"] {
        let mut rt = window_at_scale((width, height), SCALE);
        let (option, first, second, fonso) = (
            long("An option"),
            long("A choice"),
            long("Another choice"),
            long("A Fonso"),
        );
        rt.update(move |s, _| {
            scene_named("instructions")(s);
            let window = s.windows.first_id();
            let editor = match s.windows.get_mut(window).dialog.as_mut() {
                Some(Dialog::PersonaEditor(opened)) => opened,
                _ => return,
            };
            let mut form = alfonso_core::panes::persona_template::options::Form::new();
            form.set_title(&option);
            form.set_id("long");
            form.set_choice_title(0, &first);
            form.set_choice_id(0, "first");
            form.set_choice_title(1, &second);
            form.set_choice_id(1, "second");
            let _ = editor.options.apply(&form);
            let own = editor.options.own().unwrap_or_default().to_vec();
            super::source::preview_scene(s);
            let Some(Dialog::PersonaPreview(opened)) = s.windows.get_mut(window).dialog.as_mut()
            else {
                return;
            };
            let subject = Subject::Option {
                id: "long".into(),
                title: option.clone(),
            };
            opened.pair =
                alfonso_core::panes::persona_template::preview::Pair::first(subject, &own);
            if state == "context" {
                let mut setup = opened.setup.clone().unwrap();
                setup.against = Against::Fonso {
                    id: AgentId::new("long").unwrap(),
                    name: fonso,
                };
                opened.view = View::Settings(Box::new(setup));
            }
        });
        settle(&mut rt, 4);
        write(
            &mut rt,
            &mut pictures,
            &format!("long-{state}-980"),
            (width, height),
        );
    }
}

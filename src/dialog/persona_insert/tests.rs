//! Insert value, Insert condition on served inputs and Template inputs in a
//! window: what each state shows from the pinned preview sample, the keyboard
//! reaching every control, and presses that reach a dialog or an editor opened
//! again since they were drawn.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::Tab;
use alfonso_core::panes::persona_template::condition::{
    CONDITION_TITLE, INCLUDE_WHEN, INSERT_VALUE_TITLE, TEMPLATE_INPUTS_TITLE,
};
use alfonso_core::panes::persona_template::vocabulary::{
    ALL_MATCH, CHECKS_FIRST, DONE, Guard, INCLUDE_SELECTED_WHEN, INPUTS_INTRO, INPUTS_NOTE,
    IS_AVAILABLE, Input, LEAVE_SENTENCE, NOT_READ, TOOL_NOTE,
};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::condition::{
    self, Pick, add_as_drawn, insert_as_drawn as insert_rows_as_drawn, open_combine_as_drawn,
    open_inputs_as_drawn, open_names_as_drawn, open_tests_as_drawn, pick_input_as_drawn,
    remove_as_drawn, set_any_as_drawn, set_negated_as_drawn, type_value_for_test, typed_as_drawn,
};
use super::value::{
    self, insert_as_drawn, open_guards_as_drawn, pick_as_drawn, pick_group_as_drawn,
    searched_as_drawn, set_guard_as_drawn,
};
use super::{Form, inputs};
use crate::dialog::Dialog;
use crate::dialog::persona_editor::{Opened as Editor, held_mut};
use crate::dialog::persona_instructions::REVIEWER_PROMPT;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::settle;
use crate::state::{App, FIRST, WindowId};

const SIZE: (f32, f32) = (1280., 800.);

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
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

fn text(rt: &Runtime<App>) -> String {
    editor(rt).instructions.rules.text().unwrap().to_owned()
}

fn form(rt: &Runtime<App>) -> Option<&Form> {
    match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::PersonaInsert(opened)) => opened.form.as_ref(),
        _ => None,
    }
}

fn value_dialog(rt: &Runtime<App>) -> &value::Opened {
    match form(rt) {
        Some(Form::Value(opened)) => opened,
        _ => panic!("Insert value is on top"),
    }
}

fn rows_dialog(rt: &Runtime<App>) -> &condition::Opened {
    match form(rt) {
        Some(Form::Rows(opened)) => opened,
        _ => panic!("Insert condition on served inputs is on top"),
    }
}

fn no_menu(rt: &Runtime<App>) -> bool {
    rt.state.windows.first().menu.is_none()
}

fn close_menu(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.get_mut(FIRST).menu = None);
    settle(rt, 2);
}

/// The scene's editor and dialog opened again over the window, as the
/// scene opens them, and the new editor's token.
fn reopen(rt: &mut Runtime<App>, name: &str) -> OpeningToken {
    let again = crate::dialog::persona_editor::scenes::SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .map(|(_, scene)| *scene)
        .unwrap();
    rt.update(move |s, _| again(s));
    settle(rt, 2);
    token(rt)
}

// --- Sample states ---

/// Insert value lists the served groups and values, and inserts the
/// served path, never a sample value.
#[test]
fn insert_value_offers_the_served_values_and_inserts_their_path() {
    let mut rt = scene("persona-editor-values", SIZE);
    for words in [
        INSERT_VALUE_TITLE,
        "This Fonso",
        "Model",
        "Provider",
        "model.provider",
        "Text",
        "Model family",
        "May be missing",
        "Will insert",
        "{{ model.provider }}",
        "The actual provider is filled in when the persona runs.",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, tx| insert_as_drawn(s, window, token, tx));
    settle(&mut rt, 2);
    assert!(form(&rt).is_none(), "Insert closes the dialog");
    let written = text(&rt);
    assert!(written.contains("{{ model.provider }}"));
    assert_eq!(written.replace("{{ model.provider }}", ""), REVIEWER_PROMPT);
}

/// A value that may be missing gets its guard: without it, the whole
/// sentence is left out, as the optional state draws.
#[test]
fn a_value_that_may_be_missing_leaves_out_its_sentence() {
    let mut rt = scene("persona-editor-optional", SIZE);
    for words in [
        "Project folder",
        "project.root",
        "May be missing",
        "If there is no project folder",
        LEAVE_SENTENCE,
        CHECKS_FIRST,
        "{% if project.root is defined %}",
        "Work in {{ project.root }}.",
        "{% endif %}",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, tx| insert_as_drawn(s, window, token, tx));
    settle(&mut rt, 2);
    assert!(
        text(&rt).ends_with(
            "\n{% if project.root is defined %}\nWork in {{ project.root }}.\n{% endif %}"
        )
    );
}

/// Model, provider and effort conditions write the served paths as shown.
#[test]
fn model_conditions_write_the_served_paths() {
    let mut rt = scene("persona-editor-model-condition", SIZE);
    for words in [
        CONDITION_TITLE,
        INCLUDE_SELECTED_WHEN,
        ALL_MATCH,
        "Model \u{b7} Provider",
        "Model \u{b7} ID",
        "Model \u{b7} Variant",
        "{% if model.provider == \"openai\" and model.id == \"gpt-6.2-sol\"",
        "    and model.variant == \"xhigh\" %}",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, tx| insert_rows_as_drawn(s, window, token, tx));
    settle(&mut rt, 2);
    assert!(text(&rt).ends_with(
        "    and model.variant == \"xhigh\" %}\nInclude an example for each finding.\n{% endif %}"
    ));
}

/// A tool condition tests whether the served tool is available and
/// changes nothing but the instructions: the persona's tools stay as they
/// were.
#[test]
fn a_tool_condition_checks_the_tool_and_does_not_add_it() {
    let mut rt = scene("persona-editor-tool-condition", SIZE);
    for words in [
        "Tool",
        "Web search  \u{b7}  web_search",
        IS_AVAILABLE,
        TOOL_NOTE,
        "{% if tools.web_search %}",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(
        !shows(&rt, ALL_MATCH),
        "one condition has nothing to combine"
    );
    let tools = editor(&rt).lists.clone();
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, tx| insert_rows_as_drawn(s, window, token, tx));
    settle(&mut rt, 2);
    assert!(text(&rt).ends_with(
        "{% if tools.web_search %}\nCheck version numbers with web search.\n{% endif %}"
    ));
    assert_eq!(editor(&rt).lists, tools);
}

/// Template inputs lists the same served groups, with what each holds.
#[test]
fn template_inputs_list_the_served_groups() {
    let rt = scene("persona-editor-vocabulary", SIZE);
    for words in [
        TEMPLATE_INPUTS_TITLE,
        INPUTS_INTRO,
        "This Fonso",
        "The model this chat runs on.",
        "Worker templates",
        INPUTS_NOTE,
        DONE,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
}

/// Until a preview has served the inputs, the dialogs say so and Insert
/// waits.
#[test]
fn nothing_is_offered_before_a_preview_serves_the_inputs() {
    let mut rt = scene("persona-editor-instructions", SIZE);
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, _| value::open_as_drawn(s, window, token));
    settle(&mut rt, 2);
    assert!(shows(&rt, NOT_READ));
    assert!(disabled(&rt, &value::key(token, "insert")));
    rt.update(crate::dialog::close);
    settle(&mut rt, 2);
    rt.update(move |s, _| inputs::open_as_drawn(s, window, token));
    settle(&mut rt, 2);
    assert!(shows(&rt, NOT_READ));
}

/// With no option of the persona's own but inputs served, Insert
/// condition… opens the condition on served inputs.
#[test]
fn insert_condition_without_an_option_tests_a_served_input() {
    let mut rt = scene("persona-editor-model-condition", SIZE);
    rt.update(crate::dialog::close);
    settle(&mut rt, 2);
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, tx| {
        crate::dialog::persona_instructions::condition::open_as_drawn(s, window, token, tx)
    });
    settle(&mut rt, 2);
    assert!(shows(&rt, INCLUDE_SELECTED_WHEN));
    assert_eq!(editor(&rt).tab(), Tab::Instructions);
}

/// Picking an option of the author's in a row's first picker moves to the
/// condition on options, and a served input picked there moves back.
#[test]
fn the_two_condition_forms_move_between_each_other() {
    let mut rt = scene("persona-editor-tool-condition", SIZE);
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, _| {
        let editor = held_mut(s, window, token).unwrap();
        let mut form = alfonso_core::panes::persona_template::options::Form::new();
        form.set_title("Answer length");
        form.set_id("length");
        for (at, (title, id)) in [("Brief", "brief"), ("Detailed", "detailed")]
            .into_iter()
            .enumerate()
        {
            form.set_choice_title(at, title);
            form.set_choice_id(at, id);
        }
        editor.options.apply(&form).unwrap();
    });
    rt.update(move |s, _| pick_input_as_drawn(s, window, token, 0, Pick::Option("length".into())));
    settle(&mut rt, 2);
    assert!(shows(&rt, INCLUDE_WHEN) && shows(&rt, "Answer length"));
    let input = Input::Value("model.provider".into());
    rt.update(move |s, _| {
        crate::dialog::persona_insert::condition::switch_to(s, window, token, input)
    });
    settle(&mut rt, 2);
    assert!(shows(&rt, INCLUDE_SELECTED_WHEN));
    assert!(shows(&rt, "Model \u{b7} Provider"));
}

// --- The keyboard ------------------------------------------------------------------

/// Up and Down move between groups and between values; Return on one
/// shows or picks it, without a pointer.
#[test]
fn the_keyboard_moves_through_the_groups_and_values() {
    let mut rt = scene("persona-editor-values", SIZE);
    let token = token(&rt);
    focus(&mut rt, value::key(token, "group-model"));
    press(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(value::key(token, "group-harness")));
    press(&mut rt, Key::Enter);
    assert!(shows(&rt, "Harness ID"));
    focus(&mut rt, value::key(token, "group-model"));
    press(&mut rt, Key::Enter);
    focus(&mut rt, value::key(token, "value-model.provider"));
    press(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(value::key(token, "value-model.id")));
    press(&mut rt, Key::Enter);
    assert!(shows(&rt, "{{ model.id }}"));
    press(&mut rt, Key::Up);
    assert_eq!(
        focused(&rt),
        Some(value::key(token, "value-model.provider"))
    );
}

/// Return on a condition's pickers opens their menus.
#[test]
fn the_keyboard_opens_each_condition_picker() {
    let mut rt = scene("persona-editor-model-condition", SIZE);
    let token = token(&rt);
    for control in ["combine", "0-input", "0-test"] {
        focus(&mut rt, condition::key(token, control));
        press(&mut rt, Key::Enter);
        assert!(!no_menu(&rt), "{control}");
        close_menu(&mut rt);
    }
}

// --- Presses drawn for an earlier opening ------------------------------------------

/// Every press in Insert value acts only on the dialog it was drawn for.
#[test]
fn insert_value_presses_drawn_for_an_earlier_opening_change_nothing() {
    let name = "persona-editor-values";
    let mut rt = scene(name, SIZE);
    let earlier = token(&rt);
    let now = reopen(&mut rt, name);
    assert_ne!(earlier, now);
    let window = window(&rt);
    let query = |rt: &Runtime<App>| value_dialog(rt).form().query().to_owned();

    rt.update(move |s, _| {
        if let Some(Dialog::PersonaInsert(opened)) = s.windows.get_mut(window).dialog.as_mut()
            && let Some(Form::Value(opened)) = opened.form.as_mut()
        {
            *opened.search_mut() = rune::TextEdit::new("zone");
        }
    });
    rt.update(move |s, _| searched_as_drawn(s, window, earlier));
    assert_eq!(query(&rt), "");
    rt.update(move |s, _| searched_as_drawn(s, window, now));
    assert_eq!(query(&rt), "zone");

    rt.update(move |s, _| pick_group_as_drawn(s, window, earlier, "harness"));
    assert_eq!(query(&rt), "zone");
    rt.update(move |s, _| pick_group_as_drawn(s, window, now, "model"));
    assert_eq!(query(&rt), "");

    rt.update(move |s, _| pick_as_drawn(s, window, earlier, "model.id"));
    let picked = |rt: &Runtime<App>| {
        let offers = editor(rt)
            .served
            .as_ref()
            .unwrap()
            .offers(&editor(rt).options);
        value_dialog(rt)
            .form()
            .picked(&offers)
            .unwrap()
            .path
            .clone()
    };
    assert_eq!(picked(&rt), "model.provider");
    rt.update(move |s, _| pick_as_drawn(s, window, now, "model.family"));
    assert_eq!(picked(&rt), "model.family");

    rt.update(move |s, tx| open_guards_as_drawn(s, earlier, tx));
    settle(&mut rt, 2);
    assert!(no_menu(&rt));
    rt.update(move |s, tx| open_guards_as_drawn(s, now, tx));
    settle(&mut rt, 2);
    assert!(!no_menu(&rt));
    close_menu(&mut rt);

    rt.update(move |s, _| set_guard_as_drawn(s, window, earlier, Guard::Value));
    assert_eq!(value_dialog(&rt).form().guard(), Guard::Sentence);
    rt.update(move |s, _| set_guard_as_drawn(s, window, now, Guard::Value));
    assert_eq!(value_dialog(&rt).form().guard(), Guard::Value);

    rt.update(move |s, tx| insert_as_drawn(s, window, earlier, tx));
    settle(&mut rt, 2);
    assert_eq!(text(&rt), REVIEWER_PROMPT);
    rt.update(move |s, tx| insert_as_drawn(s, window, now, tx));
    settle(&mut rt, 2);
    assert!(text(&rt).contains("{% if model.family is defined %}{{ model.family }}{% endif %}"));
}

/// Insert value acts only while the instructions are as they were when
/// the dialog took its selection.
#[test]
fn insert_value_drawn_before_the_instructions_changed_writes_nothing() {
    let mut rt = scene("persona-editor-values", SIZE);
    let (window, token) = (window(&rt), token(&rt));
    rt.update(move |s, _| {
        let editor = held_mut(s, window, token).unwrap();
        editor.instructions.rules.set_text("Changed.");
    });
    rt.update(move |s, tx| insert_as_drawn(s, window, token, tx));
    settle(&mut rt, 2);
    assert!(form(&rt).is_some(), "the dialog stays open");
    assert_eq!(text(&rt), "Changed.");
}

/// Every press in Insert condition on served inputs acts only on the
/// dialog it was drawn for.
#[test]
fn condition_presses_drawn_for_an_earlier_opening_change_nothing() {
    let name = "persona-editor-model-condition";
    let mut rt = scene(name, SIZE);
    let earlier = token(&rt);
    let now = reopen(&mut rt, name);
    assert_ne!(earlier, now);
    let window = window(&rt);
    let rows = |rt: &Runtime<App>| rows_dialog(rt).form().clone();

    type Menu = fn(&mut App, OpeningToken, &mut rune::Tx);
    let menus: [Menu; 4] = [
        |s, token, tx| open_inputs_as_drawn(s, token, 0, tx),
        |s, token, tx| open_tests_as_drawn(s, token, 0, tx),
        |s, token, tx| open_combine_as_drawn(s, token, tx),
        |s, token, tx| open_names_as_drawn(s, token, 0, tx),
    ];
    for (at, menu) in menus.into_iter().enumerate() {
        rt.update(move |s, tx| menu(s, earlier, tx));
        settle(&mut rt, 2);
        assert!(no_menu(&rt), "menu {at} drawn earlier");
        if at < 3 {
            rt.update(move |s, tx| menu(s, now, tx));
            settle(&mut rt, 2);
            assert!(!no_menu(&rt), "menu {at} drawn now");
            close_menu(&mut rt);
        }
    }

    let before = rows(&rt);
    let tool = Pick::Input(Input::Presence {
        parent: "tools".into(),
        key: "web_search".into(),
    });
    let stale = tool.clone();
    rt.update(move |s, _| pick_input_as_drawn(s, window, earlier, 0, stale));
    rt.update(move |s, _| set_negated_as_drawn(s, window, earlier, 1, true));
    rt.update(move |s, _| set_any_as_drawn(s, window, earlier, true));
    rt.update(move |s, _| add_as_drawn(s, window, earlier));
    rt.update(move |s, _| remove_as_drawn(s, window, earlier, 2));
    rt.update(move |s, _| typed_as_drawn(s, window, earlier, 0));
    rt.update(move |s, tx| insert_rows_as_drawn(s, window, earlier, tx));
    settle(&mut rt, 2);
    assert_eq!(rows(&rt), before, "nothing drawn earlier changed the form");
    assert_eq!(text(&rt), REVIEWER_PROMPT);
    rt.update(move |s, _| {
        crate::dialog::persona_instructions::condition::switch_to(s, window, earlier, "length")
    });
    assert_eq!(rows(&rt), before);

    rt.update(move |s, _| set_any_as_drawn(s, window, now, true));
    assert!(rows(&rt).any());
    rt.update(move |s, _| set_negated_as_drawn(s, window, now, 1, true));
    assert!(rows(&rt).rows()[1].negated);
    rt.update(move |s, _| remove_as_drawn(s, window, now, 2));
    assert_eq!(rows(&rt).rows().len(), 2);
    rt.update(move |s, _| add_as_drawn(s, window, now));
    assert_eq!(rows(&rt).rows().len(), 3);
    rt.update(move |s, _| type_value_for_test(s, window, now, 2, "x"));
    assert_eq!(rows(&rt).rows()[2].value, "x");
    rt.update(move |s, _| pick_input_as_drawn(s, window, now, 0, tool));
    assert!(matches!(rows(&rt).rows()[0].input, Input::Presence { .. }));
    rt.update(move |s, tx| insert_rows_as_drawn(s, window, now, tx));
    settle(&mut rt, 2);
    assert!(text(&rt).contains("{% if tools.web_search or model.id != \"gpt-6.2-sol\""));
}

/// Opening the dialogs from an editor opened again since opens nothing.
#[test]
fn opening_drawn_for_an_earlier_editor_opens_nothing() {
    let name = "persona-editor-tool-condition";
    let mut rt = scene(name, SIZE);
    let earlier = token(&rt);
    rt.update(crate::dialog::close);
    settle(&mut rt, 2);
    let now = reopen(&mut rt, "persona-editor-instructions");
    assert_ne!(earlier, now);
    let window = window(&rt);
    rt.update(move |s, _| value::open_as_drawn(s, window, earlier));
    rt.update(move |s, _| inputs::open_as_drawn(s, window, earlier));
    rt.update(move |s, _| {
        condition::open(s, window, earlier, String::new());
    });
    settle(&mut rt, 2);
    assert!(form(&rt).is_none());
    rt.update(move |s, _| inputs::open_as_drawn(s, window, now));
    settle(&mut rt, 2);
    assert!(matches!(form(&rt), Some(Form::Inputs(opened)) if opened.token() == now));
}

// --- Pictures for design-check ------------------------------------------------------

/// Draws the values, optional, model-condition, tool-condition and vocabulary
/// states at each of these sizes into `$PERSONA_PICTURES/<state>-<width>`: the
/// picture as PNG, and as JSON the words and box, in points, of each piece of
/// text, for a script to make design-check's frames from. The instructions'
/// text field is one piece of text, listed with its line height. Then long
/// words in every place a name goes, at the narrowest size, to look at. Run by
/// hand, on a computer with a graphics device.
#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn picture_each_insert_state() {
    use crate::screen_tests::gpu::Pictures;
    use crate::screen_tests::window_at_scale;
    use serde_json::json;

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
        for state in [
            "values",
            "optional",
            "model-condition",
            "tool-condition",
            "vocabulary",
        ] {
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
                    let line = (element.key.as_deref() == Some(field.as_str())).then_some(22.);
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
    // option's title among the values, a long search, and a long typed
    // value and selection in the condition.
    let (width, height) = SIZES[0];
    let long = |what: &str| {
        format!("{what} with a remarkably long name that keeps going well past its row")
    };
    let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
    for state in ["values", "model-condition", "vocabulary"] {
        let mut rt = window_at_scale((width, height), SCALE);
        let title = long("An option");
        rt.update(move |s, _| {
            scene_named(state)(s);
            let window = s.windows.first_id();
            let Some(token) = super::scene_editor(s).map(|editor| editor.token()) else {
                return;
            };
            if let Some(editor) = held_mut(s, window, token) {
                let mut form = alfonso_core::panes::persona_template::options::Form::new();
                form.set_title(&title);
                form.set_id("a_remarkably_long_option_id_that_keeps_going_well_past_its_row");
                form.set_choice_title(0, &title);
                form.set_choice_id(0, "first");
                let _ = editor.options.apply(&form);
            }
            match state {
                "values" => value::pick_group_as_drawn(s, window, token, "options"),
                "model-condition" => {
                    condition::type_value_for_test(s, window, token, 1, &long("A model"))
                }
                _ => {}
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

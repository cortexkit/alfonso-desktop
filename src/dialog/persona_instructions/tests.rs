//! The editor's Instructions tab and its Insert condition dialog in a window:
//! what each state shows, the keyboard selecting text and working every
//! control, and presses that reach an editor or a dialog opened again since
//! they were drawn.

use alfonso_core::panes::persona_authoring::{ComputerId, OpeningToken};
use alfonso_core::panes::persona_editor::{Entry, Origin, Start, Tab};
use alfonso_core::panes::persona_template::condition::{
    ADD_CONDITION, CONDITION_TITLE, HEADING, INCLUDE_WHEN, INSERT, INSERT_CONDITION, INSERT_VALUE,
    INSERT_VALUE_TITLE, PREVIEW, PUBLIC_NOTE, TEMPLATE_INPUTS, TEMPLATE_INPUTS_TITLE, wrap,
};
use alfonso_core::wire::persona_authoring::private::ForkedFrom;
use alfonso_core::wire::persona_authoring::{ExactVersion, PackageName};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::condition::{
    Opened as ConditionDialog, insert_as_drawn, open_as_drawn, open_choices_as_drawn,
    open_options_as_drawn, pick_choice_as_drawn, pick_option_as_drawn,
};
use super::editor::{
    edited_as_drawn, open_inputs_as_drawn, open_preview_as_drawn, open_value_as_drawn,
};
use super::{EXAMPLE, REVIEWER_PROMPT, condition_key, field_key, key};
use crate::dialog::Dialog;
use crate::dialog::persona_editor::{Opened as Editor, held_mut};
use crate::panes::catalog::personas::HERE;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::settle;
use crate::state::{App, FIRST};

const SIZE: (f32, f32) = (1280., 800.);

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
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

/// The editor, on top or under a dialog.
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

fn text(rt: &Runtime<App>) -> Option<String> {
    editor(rt).instructions.rules.text().map(str::to_owned)
}

/// The Insert condition dialog, when it is on top.
fn dialog(rt: &Runtime<App>) -> Option<&ConditionDialog> {
    match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::PersonaInsert(opened)) => opened.condition.as_ref(),
        _ => None,
    }
}

fn press_with(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 2);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    press_with(rt, key, Mods::default());
}

fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

fn focus(rt: &mut Runtime<App>, control: String) {
    rt.update(move |_, tx| crate::ui::focus(tx, control));
    settle(rt, 2);
}

/// Answer length added to the editor's options.
fn define_answer_length(rt: &mut Runtime<App>) {
    rt.update(|s, _| super::define_answer_length(s));
    settle(rt, 2);
}

/// The scene's editor opened again over the window, as the scene opens
/// it, and its new token.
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

/// The tab shows the instructions as one editable template, with every action
/// around it.
#[test]
fn the_tab_shows_the_instructions_and_their_actions() {
    let rt = scene("persona-editor-instructions", SIZE);
    for words in [
        HEADING,
        INSERT_VALUE,
        INSERT_CONDITION,
        PREVIEW,
        TEMPLATE_INPUTS,
        PUBLIC_NOTE,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let token = token(&rt);
    assert_eq!(text(&rt).as_deref(), Some(REVIEWER_PROMPT));
    assert!(has_key(&rt, &field_key(token)), "the text field");
    assert!(!disabled(&rt, &field_key(token)));
    for control in [
        "insert-value",
        "insert-condition",
        "preview",
        "template-inputs",
    ] {
        assert!(!disabled(&rt, &key(token, control)), "{control}");
    }
}

/// The select state has the last sentence selected.
#[test]
fn the_select_state_selects_the_last_sentence() {
    let rt = scene("persona-editor-select", SIZE);
    assert_eq!(editor(&rt).instructions.edit.selected(), EXAMPLE);
}

/// The condition state shows the option and choice by title, the quoted
/// sentence, which choice skips it, and Add condition unavailable.
#[test]
fn the_condition_dialog_names_the_option_and_choice_by_title() {
    let rt = scene("persona-editor-condition", SIZE);
    let opened = dialog(&rt).expect("Insert condition is open");
    assert_eq!(opened.form().selected(), EXAMPLE);
    for words in [
        CONDITION_TITLE,
        INCLUDE_WHEN,
        "is",
        "Answer length",
        "Detailed",
        EXAMPLE,
        "For Brief, the instructions will skip this sentence.",
        ADD_CONDITION,
        INSERT,
        "Cancel",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let token = token(&rt);
    let add = format!("persona-condition-{}-add", token.0);
    assert!(
        disabled(&rt, &add),
        "Add condition waits for combined conditions"
    );
    let insert = format!("persona-condition-{}-insert", token.0);
    assert!(!disabled(&rt, &insert));
    // No template syntax shows anywhere in the dialog.
    assert!(
        !rt.elements()
            .iter()
            .any(|element| element.text.as_deref().is_some_and(|t| t.contains("{%"))),
        "nothing typed as template text"
    );
}

/// The inserted state holds the sentence wrapped in ordinary template
/// text, in the one template the person goes on editing.
#[test]
fn the_inserted_state_wraps_the_sentence_in_template_text() {
    let rt = scene("persona-editor-inserted", SIZE);
    assert!(dialog(&rt).is_none());
    let start = REVIEWER_PROMPT.find(EXAMPLE).unwrap();
    let (expected, _) = wrap(
        REVIEWER_PROMPT,
        start..start + EXAMPLE.len(),
        "length",
        "detailed",
    );
    assert_eq!(text(&rt), Some(expected.clone()));
    assert!(expected.contains("{% if options.length == \"detailed\" %}\n"));
    assert_eq!(editor(&rt).instructions.edit.text, expected);
    assert_eq!(editor(&rt).instructions.rules.revision(), 1);
}

/// Typing in the text field changes the instructions, and the template
/// text Insert wrote can be edited like any other.
#[test]
fn the_template_stays_editable_after_insert() {
    let mut rt = scene("persona-editor-inserted", SIZE);
    let token = token(&rt);
    focus(&mut rt, field_key(token));
    press_with(
        &mut rt,
        Key::End,
        Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        },
    );
    press(&mut rt, Key::Text("!".into()));
    let now = text(&rt).unwrap();
    assert!(now.ends_with("{% endif %}!"), "{now:?}");
    assert_eq!(editor(&rt).instructions.rules.revision(), 2);
}

/// The keyboard alone selects a sentence, reaches Insert condition…,
/// picks another choice by name and inserts the condition.
#[test]
fn the_keyboard_selects_and_inserts_a_condition() {
    let mut rt = scene("persona-editor-instructions", SIZE);
    define_answer_length(&mut rt);
    let token = token(&rt);
    focus(&mut rt, field_key(token));
    // The last line is the seventh: go down to it and select it.
    press_with(
        &mut rt,
        Key::Home,
        Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        },
    );
    for _ in 0..6 {
        press(&mut rt, Key::Down);
    }
    // On macOS Home and End go to the ends of the document. Command
    // with an arrow goes to the edge of the current line.
    if cfg!(target_os = "macos") {
        press_with(
            &mut rt,
            Key::Left,
            Mods {
                cmd: true,
                ..Mods::default()
            },
        );
        press_with(
            &mut rt,
            Key::Right,
            Mods {
                cmd: true,
                ..shift()
            },
        );
    } else {
        press(&mut rt, Key::Home);
        press_with(&mut rt, Key::End, shift());
    }
    assert_eq!(editor(&rt).instructions.edit.selected(), EXAMPLE);

    // Back past Preview… to Insert condition….
    press_with(&mut rt, Key::Tab, shift());
    assert_eq!(focused(&rt), Some(key(token, "preview")));
    press_with(&mut rt, Key::Tab, shift());
    assert_eq!(focused(&rt), Some(condition_key(token)));
    press(&mut rt, Key::Enter);
    let opened = dialog(&rt).expect("Return opens Insert condition");
    assert_eq!(opened.form().selected(), EXAMPLE);
    assert_eq!(opened.form().choice(), "detailed");

    // The option picker, then Tab to the choice picker.
    let option = format!("persona-condition-{}-option", token.0);
    let choice = format!("persona-condition-{}-choice", token.0);
    focus(&mut rt, option.clone());
    press(&mut rt, Key::Text(" ".into()));
    assert!(rt.state.windows.first().menu.is_some(), "Space opens it");
    // Return takes the option already picked, keeping its choice.
    press(&mut rt, Key::Enter);
    assert!(rt.state.windows.first().menu.is_none());
    assert_eq!(dialog(&rt).unwrap().form().choice(), "detailed");
    focus(&mut rt, option.clone());
    press(&mut rt, Key::Tab);
    assert_eq!(focused(&rt), Some(choice.clone()));
    press(&mut rt, Key::Enter);
    assert!(rt.state.windows.first().menu.is_some(), "Return opens it");
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Enter);
    assert_eq!(dialog(&rt).unwrap().form().choice(), "brief");
    assert!(shows(
        &rt,
        "For Detailed, the instructions will skip this sentence."
    ));

    focus(&mut rt, format!("persona-condition-{}-insert", token.0));
    press(&mut rt, Key::Enter);
    assert!(dialog(&rt).is_none(), "Insert closes the dialog");
    let start = REVIEWER_PROMPT.find(EXAMPLE).unwrap();
    let (expected, _) = wrap(
        REVIEWER_PROMPT,
        start..start + EXAMPLE.len(),
        "length",
        "brief",
    );
    assert_eq!(text(&rt), Some(expected));
    assert_eq!(focused(&rt), Some(condition_key(token)));
}

/// Insert value…, Preview… and Template inputs… each open their dialog
/// from the keyboard, and Cancel or Esc brings the keyboard back.
#[test]
fn the_other_actions_open_their_dialogs() {
    let mut rt = scene("persona-editor-instructions", SIZE);
    let token = token(&rt);
    for (control, title) in [
        ("insert-value", INSERT_VALUE_TITLE.to_owned()),
        (
            "preview",
            "Preview Reviewer\u{2019}s instructions".to_owned(),
        ),
        ("template-inputs", TEMPLATE_INPUTS_TITLE.to_owned()),
    ] {
        focus(&mut rt, key(token, control));
        press(&mut rt, Key::Enter);
        assert!(shows(&rt, &title), "{title}");
        assert!(dialog(&rt).is_none(), "not the condition form");
        press(&mut rt, Key::Escape);
        assert!(!shows(&rt, &title), "{title} closes");
        assert_eq!(focused(&rt), Some(key(token, control)));
    }
}

/// With no option yet, Insert condition… shows the Options tab with Add
/// option… holding the keyboard.
#[test]
fn insert_condition_with_no_option_leads_to_add_option() {
    let mut rt = scene("persona-editor-instructions", SIZE);
    let token = token(&rt);
    focus(&mut rt, condition_key(token));
    press(&mut rt, Key::Enter);
    assert!(dialog(&rt).is_none());
    assert_eq!(editor(&rt).tab(), Tab::Options);
    assert_eq!(
        focused(&rt),
        Some(format!("persona-options-{}-add", token.0))
    );
}

/// Until a copy's source was read its instructions aren't known and can't
/// change: the tab says it is being read, and no action changes them.
#[test]
fn a_copy_says_its_source_is_being_read_and_changes_nothing() {
    let mut rt = scene("persona-editor-update", SIZE);
    rt.update(|s, _| {
        let entry = Entry {
            start: Start::ForkCatalog {
                release: ForkedFrom {
                    name: PackageName::parse("@cortexkit/persona-code").unwrap(),
                    version: ExactVersion::parse("2.0.0").unwrap(),
                },
                title: "Code".into(),
            },
            computer: ComputerId::new(HERE),
            generation: s.data.persona_list.generation,
            origin: Origin::Catalog,
        };
        let window = s.windows.first_id();
        let opened = crate::dialog::persona_editor::opened_over(
            s,
            window,
            entry,
            Some("Studio".into()),
            String::new(),
        )
        .on(Tab::Instructions);
        s.open_dialog(window, Dialog::PersonaEditor(Box::new(opened)));
    });
    settle(&mut rt, 2);
    let token = token(&rt);
    assert!(shows(&rt, "Reading what Code is made of\u{2026}"));
    assert!(!has_key(&rt, &field_key(token)));
    for control in ["insert-value", "insert-condition", "preview"] {
        assert!(disabled(&rt, &key(token, control)), "{control}");
    }
    let window = rt.state.windows.first_id();
    rt.update(move |s, tx| open_as_drawn(s, window, token, tx));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_none());
    assert_eq!(editor(&rt).tab(), Tab::Instructions);
    assert_eq!(text(&rt), None);
}

/// Every press on the tab acts only on the opening it was drawn for: a
/// change to the text field and each button that reach an editor opened
/// again since do nothing; drawn for the editor open now, they act.
#[test]
fn tab_presses_drawn_for_an_earlier_opening_do_nothing() {
    let name = "persona-editor-instructions";
    let mut rt = scene(name, SIZE);
    let earlier = token(&rt);
    let now = reopen(&mut rt, name);
    assert_ne!(earlier, now);
    let window = rt.state.windows.first_id();

    rt.update(move |s, _| {
        held_mut(s, window, now).unwrap().instructions.edit = rune::TextEdit::new("Changed.");
    });
    rt.update(move |s, _| edited_as_drawn(s, window, earlier));
    assert_eq!(text(&rt).as_deref(), Some(REVIEWER_PROMPT));
    rt.update(move |s, _| edited_as_drawn(s, window, now));
    assert_eq!(text(&rt).as_deref(), Some("Changed."));

    type Press = fn(&mut App, crate::state::WindowId, OpeningToken, &mut rune::Tx);
    let presses: [(Press, &str); 4] = [
        (open_value_as_drawn, INSERT_VALUE_TITLE),
        (
            open_preview_as_drawn,
            "Preview Reviewer\u{2019}s instructions",
        ),
        (open_inputs_as_drawn, TEMPLATE_INPUTS_TITLE),
        (open_as_drawn, CONDITION_TITLE),
    ];
    define_answer_length(&mut rt);
    for (act, title) in presses {
        rt.update(move |s, tx| act(s, window, earlier, tx));
        settle(&mut rt, 2);
        assert!(!shows(&rt, title), "{title} drawn earlier opens nothing");
        assert!(matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::PersonaEditor(_))
        ));
        rt.update(move |s, tx| act(s, window, now, tx));
        settle(&mut rt, 2);
        assert!(shows(&rt, title), "{title} drawn now opens");
        rt.update(crate::dialog::close);
        settle(&mut rt, 2);
    }
    // With no option, a stale Insert condition… doesn't switch tabs either.
    let now = reopen(&mut rt, name);
    rt.update(move |s, tx| open_as_drawn(s, window, earlier, tx));
    settle(&mut rt, 2);
    assert_eq!(editor(&rt).tab(), Tab::Instructions);
    rt.update(move |s, tx| open_as_drawn(s, window, now, tx));
    settle(&mut rt, 2);
    assert_eq!(editor(&rt).tab(), Tab::Options);
}

/// Every press in the dialog acts only on the dialog it was drawn for:
/// the menus, a pick from them and Insert that reach a dialog opened
/// again since change nothing; drawn for the dialog open now, they act.
#[test]
fn dialog_presses_drawn_for_an_earlier_opening_change_nothing() {
    let name = "persona-editor-condition";
    let mut rt = scene(name, SIZE);
    let earlier = token(&rt);
    let now = reopen(&mut rt, name);
    assert_ne!(earlier, now);
    let window = rt.state.windows.first_id();
    let choice = |rt: &Runtime<App>| dialog(rt).unwrap().form().choice().to_owned();

    rt.update(move |s, tx| open_options_as_drawn(s, earlier, tx));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().menu.is_none());
    rt.update(move |s, tx| open_options_as_drawn(s, now, tx));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().menu.is_some());
    rt.update(|s, _| *s.windows.get_mut(FIRST).menu = None);

    rt.update(move |s, tx| open_choices_as_drawn(s, earlier, tx));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().menu.is_none());
    rt.update(move |s, tx| open_choices_as_drawn(s, now, tx));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().menu.is_some());
    rt.update(|s, _| *s.windows.get_mut(FIRST).menu = None);

    rt.update(move |s, _| pick_choice_as_drawn(s, window, earlier, "brief"));
    assert_eq!(choice(&rt), "detailed");
    rt.update(move |s, _| pick_choice_as_drawn(s, window, now, "brief"));
    assert_eq!(choice(&rt), "brief");

    // Picking the option again from a stale menu doesn't reset the choice.
    rt.update(move |s, _| pick_option_as_drawn(s, window, earlier, "length"));
    assert_eq!(choice(&rt), "brief");

    rt.update(move |s, tx| insert_as_drawn(s, window, earlier, tx));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_some());
    assert_eq!(text(&rt).as_deref(), Some(REVIEWER_PROMPT));
    rt.update(move |s, tx| insert_as_drawn(s, window, now, tx));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_none());
    assert!(text(&rt).unwrap().contains("options.length == \"brief\""));
}

/// A pick of another option takes that option's first choice besides its
/// default, and only from the dialog open now.
#[test]
fn picking_an_option_takes_its_first_choice_besides_the_default() {
    let mut rt = scene("persona-editor-condition", SIZE);
    let token = token(&rt);
    let window = rt.state.windows.first_id();
    rt.update(move |s, _| {
        let editor = held_mut(s, window, token).unwrap();
        let mut form = alfonso_core::panes::persona_template::options::Form::new();
        form.set_title("Tone");
        form.set_id("tone");
        for (at, (title, id)) in [("Plain", "plain"), ("Warm", "warm")].iter().enumerate() {
            form.set_choice_title(at, title);
            form.set_choice_id(at, id);
        }
        editor.options.apply(&form).unwrap();
    });
    rt.update(move |s, _| pick_option_as_drawn(s, window, token, "tone"));
    settle(&mut rt, 2);
    let form = dialog(&rt).unwrap().form();
    assert_eq!((form.option(), form.choice()), ("tone", "warm"));
    assert!(shows(&rt, "Tone") && shows(&rt, "Warm"));
}

/// Insert acts only while the instructions are as they were when the
/// dialog took its selection: changed since, nothing is wrapped.
#[test]
fn insert_drawn_before_the_instructions_changed_wraps_nothing() {
    let mut rt = scene("persona-editor-condition", SIZE);
    let token = token(&rt);
    let window = rt.state.windows.first_id();
    rt.update(move |s, _| {
        let editor = held_mut(s, window, token).unwrap();
        editor
            .instructions
            .rules
            .set_text(&REVIEWER_PROMPT.replace("Review", "Check"));
    });
    let changed = text(&rt);
    rt.update(move |s, tx| insert_as_drawn(s, window, token, tx));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_some(), "the dialog stays open");
    assert_eq!(text(&rt), changed, "nothing is wrapped");
}

// --- Pictures for design-check ------------------------------------------------------

/// The window sizes, in points, and the scale of their pictures.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
const SCALE: f32 = 2.;

/// Draws the instructions, select, condition and inserted states at each of
/// these sizes into `$PERSONA_PICTURES/<state>-<width>`: the picture as PNG,
/// and as JSON the words and box, in points, of each piece of text, for a
/// script to make design-check's frames from. The text field's words are one
/// piece of text, listed with the line height they are laid out at. Then long
/// words in every place a name goes, at the narrowest size, to look at. Run by
/// hand, on a computer with a graphics device.
#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn picture_each_instructions_state() {
    use crate::screen_tests::gpu::Pictures;
    use crate::screen_tests::window_at_scale;
    use serde_json::json;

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
    for (width, height) in SIZES {
        let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
        for state in ["instructions", "select", "condition", "inserted"] {
            let scene = scene_named(state);
            let mut rt = window_at_scale((width, height), SCALE);
            rt.update(|s, _| scene(s));
            settle(&mut rt, 4);
            let rgba = pictures.capture(&mut rt);
            let name = format!("{state}-{width}");
            rune::render::write_png(
                &dir.join(format!("{name}.png")),
                (width * SCALE) as u32,
                (height * SCALE) as u32,
                &rgba,
            )
            .unwrap();
            let token = token(&rt);
            let field = field_key(token);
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

    // Long words in every place a name goes: the instructions' lines, the
    // option's and the choice's titles in the pickers, and the quoted
    // selection, at the narrowest size.
    let (width, height) = SIZES[0];
    let long = |what: &str| {
        format!("{what} with a remarkably long name that keeps going well past its row")
    };
    let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
    for state in ["instructions", "condition"] {
        let mut rt = window_at_scale((width, height), SCALE);
        let sentence = format!(
            "{} and then {}.",
            long("A sentence"),
            long("another clause")
        );
        let (option_title, choice_title) = (long("An option"), long("A choice"));
        rt.update(move |s, _| {
            scene_named("instructions")(s);
            super::define_answer_length(s);
            let window = s.windows.first_id();
            let Some(Dialog::PersonaEditor(editor)) = s.windows.get_mut(window).dialog.as_mut()
            else {
                return;
            };
            let token = editor.token();
            let prompt = format!("{REVIEWER_PROMPT}\n{sentence}");
            editor.instructions.rules.set_text(&prompt);
            editor.instructions.edit = rune::TextEdit::new(&prompt);
            let start = prompt.find(&sentence).unwrap();
            editor
                .instructions
                .edit
                .set_selection(start, start + sentence.len());
            let own = editor.options.own().unwrap()[0].clone();
            let mut form = alfonso_core::panes::persona_template::options::Form::of(&own);
            form.set_title(&option_title);
            form.set_choice_title(1, &choice_title);
            editor.options.apply(&form).unwrap();
            if state == "condition" {
                super::condition::open_over(s, window, token);
            }
        });
        settle(&mut rt, 4);
        let rgba = pictures.capture(&mut rt);
        rune::render::write_png(
            &dir.join(format!("long-{state}-980.png")),
            (width * SCALE) as u32,
            (height * SCALE) as u32,
            &rgba,
        )
        .unwrap();
    }
}

//! The editor's Options tab and its Add option dialog in a window: what each
//! state shows, the keyboard reaching and working every control, and presses
//! that reach an editor or a dialog opened again since they were drawn.

use alfonso_core::panes::persona_authoring::{ComputerId, OpeningToken};
use alfonso_core::panes::persona_editor::{Entry, Origin, Start, Tab};
use alfonso_core::panes::persona_template::options::{
    ADD_CHOICE, ADD_OPTION, ADD_OPTION_TITLE, DONE, EDIT, EDIT_OPTION_TITLE, GO_TO_INSTRUCTIONS,
    IDS_NOTE, NO_OPTIONS, NO_OPTIONS_HELP, NOT_USED, NOT_USED_HELP,
};
use alfonso_core::wire::persona_authoring::private::ForkedFrom;
use alfonso_core::wire::persona_authoring::{Choice, ExactVersion, OptionDef, PackageName};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::edit::{
    add_choice_as_drawn, open_defaults_as_drawn, remove_choice_as_drawn, set_default_as_drawn,
    submit_as_drawn, typed_as_drawn,
};
use super::list::go_to_instructions_as_drawn;
use super::{Input, Opened, add_key, answer_length, edit_key, instructions_key, key};
use crate::dialog::Dialog;
use crate::dialog::persona_editor::{Opened as Editor, tab_key};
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

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

/// The editor, on top or under the dialog.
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

fn dialog(rt: &Runtime<App>) -> Option<&Opened> {
    match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::PersonaOptions(opened)) => Some(opened),
        _ => None,
    }
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn typing(rt: &mut Runtime<App>, words: &str) {
    press(rt, Key::Text(words.into()));
}

fn focus(rt: &mut Runtime<App>, control: String) {
    rt.update(move |_, tx| crate::ui::focus(tx, control));
    settle(rt, 2);
}

/// Presses Tab until `control` holds the keyboard, at most `most` times;
/// none when it holds it already.
fn tab_to(rt: &mut Runtime<App>, control: &str, most: usize) -> Vec<String> {
    let mut reached: Vec<String> = focused(rt).into_iter().collect();
    for _ in 0..most {
        if reached.last().map(String::as_str) == Some(control) {
            break;
        }
        press(rt, Key::Tab);
        reached.extend(focused(rt));
    }
    reached
}

fn choice(id: &str, title: &str) -> Choice {
    Choice {
        id: id.into(),
        message_tool: None,
        title: title.into(),
    }
}

/// A persona with no options says so under the heading and Add option….
#[test]
fn a_persona_with_no_options_says_so() {
    let rt = scene("persona-editor-options", SIZE);
    for words in [
        "Options",
        ADD_OPTION,
        NO_OPTIONS,
        NO_OPTIONS_HELP[0],
        NO_OPTIONS_HELP[1],
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert_eq!(editor(&rt).options.own(), Some(&[][..]), "nothing is added");
    assert!(!shows(&rt, NOT_USED));
}

/// An option the instructions don't read is marked, and Go to Instructions
/// shows the Instructions tab from the keyboard.
#[test]
fn an_unused_option_is_marked_and_leads_to_the_instructions() {
    let mut rt = scene("persona-editor-unused", SIZE);
    for words in [
        "Answer length",
        "Brief  \u{b7}  Detailed",
        "Default: Brief",
        EDIT,
        NOT_USED,
        NOT_USED_HELP,
        GO_TO_INSTRUCTIONS,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(!shows(&rt, NO_OPTIONS));
    let token = token(&rt);
    let go = instructions_key(token, "length");
    let reached = tab_to(&mut rt, &go, 20);
    assert_eq!(reached.last(), Some(&go), "Tab reaches it: {reached:?}");
    assert!(reached.contains(&add_key(token)), "{reached:?}");
    assert!(reached.contains(&edit_key(token, "length")), "{reached:?}");
    press(&mut rt, Key::Enter);
    assert_eq!(editor(&rt).tab(), Tab::Instructions);
    assert_eq!(focused(&rt), Some(tab_key(token, Tab::Instructions)));
}

/// An edit on Fonso base shows the base's Replies option under its name,
/// with nothing to change it, and still offers Add option….
#[test]
fn alfonso_bases_options_are_shown_and_left_alone() {
    let rt = scene("persona-editor-inherited", SIZE);
    for words in [
        "From Fonso base",
        "Replies",
        "Answers while working  \u{b7}  Answers at the end of the turn",
        "Default: Answers while working",
        "Fonso base defines these choices. You can add options of your own.",
        ADD_OPTION,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let token = token(&rt);
    assert!(!has_key(&rt, &edit_key(token, "reply_style")));
    assert!(has_key(&rt, &add_key(token)));
    assert!(!shows(&rt, NO_OPTIONS));
}

/// The dialog filled in adds Answer length to the draft, closes, and hands the
/// keyboard back to Add option….
#[test]
fn add_option_adds_the_option_from_the_dialog() {
    let mut rt = scene("persona-editor-option-edit", SIZE);
    assert!(dialog(&rt).is_some());
    for words in [
        ADD_OPTION_TITLE,
        "Title",
        "ID",
        "Choices",
        ADD_CHOICE,
        "Default",
        "Brief",
        IDS_NOTE,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let token = token(&rt);
    let revision = editor(&rt).options.revision();
    focus(&mut rt, key(token, "submit"));
    press(&mut rt, Key::Enter);
    assert!(dialog(&rt).is_none(), "the main button closes it");
    assert_eq!(editor(&rt).options.own(), Some(&[answer_length()][..]));
    assert_eq!(editor(&rt).options.revision(), revision + 1);
    assert!(shows(&rt, "Answer length"));
    assert_eq!(focused(&rt), Some(add_key(token)));
}

/// The keyboard alone opens Add option…, fills every field, adds a choice,
/// removes one, picks the default and adds the option.
#[test]
fn the_keyboard_defines_an_option() {
    let mut rt = scene("persona-editor-options", SIZE);
    let token = token(&rt);
    focus(&mut rt, add_key(token));
    press(&mut rt, Key::Enter);
    assert!(dialog(&rt).is_some(), "Return opens the dialog");
    let submit = key(token, "submit");
    let disabled = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(submit.as_str()))
        .is_some_and(|element| element.disabled);
    assert!(disabled, "the main button waits for a usable option");

    let title = key(token, "title");
    let reached = tab_to(&mut rt, &title, 6);
    assert_eq!(reached.last(), Some(&title), "{reached:?}");
    typing(&mut rt, "Answer length");
    press(&mut rt, Key::Tab);
    assert_eq!(focused(&rt), Some(key(token, "id")));
    typing(&mut rt, "length");
    for (serial, (words, id)) in [("Brief", "brief"), ("Long", "long")].iter().enumerate() {
        focus(&mut rt, key(token, &format!("choice-{serial}-title")));
        typing(&mut rt, words);
        press(&mut rt, Key::Tab);
        assert_eq!(
            focused(&rt),
            Some(key(token, &format!("choice-{serial}-id")))
        );
        typing(&mut rt, id);
    }

    focus(&mut rt, key(token, "add-choice"));
    press(&mut rt, Key::Enter);
    assert_eq!(focused(&rt), Some(key(token, "choice-2-title")));
    typing(&mut rt, "Detailed");
    press(&mut rt, Key::Tab);
    typing(&mut rt, "detailed");

    focus(&mut rt, key(token, "choice-1-remove"));
    press(&mut rt, Key::Enter);
    assert_eq!(focused(&rt), Some(key(token, "choice-2-remove")));
    assert!(!has_key(&rt, &key(token, "choice-1-title")));

    focus(&mut rt, key(token, "default"));
    press(&mut rt, Key::Text(" ".into()));
    assert!(rt.state.windows.first().menu.is_some(), "Space opens it");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(dialog(&rt).unwrap().form.default_choice(), Some(1));

    focus(&mut rt, submit);
    press(&mut rt, Key::Enter);
    assert!(dialog(&rt).is_none());
    let mut expected = answer_length();
    expected.default = "detailed".into();
    assert_eq!(editor(&rt).options.own(), Some(&[expected][..]));
}

/// A problem the person can't see by looking is said, and the option
/// isn't added.
#[test]
fn an_id_already_used_is_said_and_nothing_is_added() {
    let mut rt = scene("persona-editor-unused", SIZE);
    let token = token(&rt);
    focus(&mut rt, add_key(token));
    press(&mut rt, Key::Enter);
    focus(&mut rt, key(token, "id"));
    typing(&mut rt, "length");
    assert!(shows(&rt, "Another option already uses this ID."));
    let window = rt.state.windows.first_id();
    let before = editor(&rt).options.clone();
    rt.update(move |s, tx| submit_as_drawn(s, window, token, tx));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_some());
    assert_eq!(editor(&rt).options, before);
}

/// Edit… changes one of the persona's own options in place; its ID is
/// shown, not typed.
#[test]
fn edit_changes_an_option_in_place() {
    let mut rt = scene("persona-editor-unused", SIZE);
    let token = token(&rt);
    focus(&mut rt, edit_key(token, "length"));
    press(&mut rt, Key::Enter);
    assert!(shows(&rt, EDIT_OPTION_TITLE) && shows(&rt, DONE));
    assert!(!has_key(&rt, &key(token, "id")), "the ID can't be typed");
    focus(&mut rt, key(token, "title"));
    press(&mut rt, Key::End);
    typing(&mut rt, "s");
    focus(&mut rt, key(token, "submit"));
    press(&mut rt, Key::Enter);
    assert!(dialog(&rt).is_none());
    assert_eq!(
        editor(&rt).options.own().unwrap()[0],
        OptionDef {
            default: "brief".into(),
            id: "length".into(),
            title: "Answer lengths".into(),
            values: vec![choice("brief", "Brief"), choice("detailed", "Detailed")],
        }
    );
    assert_eq!(focused(&rt), Some(edit_key(token, "length")));
}

/// Until a copy's source was read its options aren't known and can't change:
/// the tab says it is being read, and has no Add option….
#[test]
fn a_copy_says_its_source_is_being_read_and_offers_nothing_to_add() {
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
        .on(Tab::Options);
        s.open_dialog(window, Dialog::PersonaEditor(Box::new(opened)));
    });
    settle(&mut rt, 2);
    let token = token(&rt);
    let window = rt.state.windows.first_id();
    assert!(shows(&rt, "Reading what Code is made of\u{2026}"));
    assert!(!has_key(&rt, &add_key(token)));
    rt.update(move |s, _| super::open(s, window, token, None));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_none());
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

/// Every press on the tab acts only on the opening it was drawn for: Add
/// option…, Edit… and Go to Instructions that reach an editor opened again
/// since do nothing; drawn for the editor open now, they act.
#[test]
fn tab_presses_drawn_for_an_earlier_opening_do_nothing() {
    let mut rt = scene("persona-editor-unused", SIZE);
    let earlier = token(&rt);
    let now = reopen(&mut rt, "persona-editor-unused");
    assert_ne!(earlier, now);
    let window = rt.state.windows.first_id();

    rt.update(move |s, tx| go_to_instructions_as_drawn(s, window, earlier, tx));
    settle(&mut rt, 2);
    assert_eq!(editor(&rt).tab(), Tab::Options);

    rt.update(move |s, _| super::open(s, window, earlier, None));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_none());
    rt.update(move |s, _| super::open(s, window, earlier, Some("length")));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_none());
    // An option that isn't there opens nothing either.
    rt.update(move |s, _| super::open(s, window, now, Some("missing")));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_none());
    rt.update(move |s, _| super::open(s, window, now, Some("length")));
    settle(&mut rt, 2);
    assert_eq!(
        dialog(&rt).map(|dialog| dialog.form.editing()),
        Some(Some("length"))
    );
    rt.update(crate::dialog::close);
    settle(&mut rt, 2);

    let now = reopen(&mut rt, "persona-editor-unused");
    rt.update(move |s, tx| go_to_instructions_as_drawn(s, window, now, tx));
    settle(&mut rt, 2);
    assert_eq!(editor(&rt).tab(), Tab::Instructions);
}

/// Every press in the dialog acts only on the dialog it was drawn for: a
/// change to a field, Add choice, a remove, the default menu and a pick
/// from it, and the main button that reach a dialog opened again since
/// change nothing; drawn for the dialog open now, they act.
#[test]
fn dialog_presses_drawn_for_an_earlier_opening_change_nothing() {
    let mut rt = scene("persona-editor-option-edit", SIZE);
    let earlier = token(&rt);
    let now = reopen(&mut rt, "persona-editor-option-edit");
    assert_ne!(earlier, now);
    let window = rt.state.windows.first_id();
    let form = |rt: &Runtime<App>| dialog(rt).unwrap().form.clone();
    let before = form(&rt);

    rt.update(move |s, _| {
        if let Some(Dialog::PersonaOptions(opened)) = s.windows.get_mut(window).dialog.as_mut() {
            opened.title = rune::TextEdit::new("Size");
        }
    });
    rt.update(move |s, _| typed_as_drawn(s, window, earlier, Input::Title));
    assert_eq!(form(&rt), before);
    rt.update(move |s, _| typed_as_drawn(s, window, now, Input::Title));
    assert_eq!(form(&rt).title(), "Size");

    rt.update(move |s, tx| add_choice_as_drawn(s, window, earlier, tx));
    assert_eq!(form(&rt).choices().len(), 2);
    rt.update(move |s, tx| add_choice_as_drawn(s, window, now, tx));
    assert_eq!(form(&rt).choices().len(), 3);

    rt.update(move |s, tx| remove_choice_as_drawn(s, window, earlier, 2, tx));
    assert_eq!(form(&rt).choices().len(), 3);
    rt.update(move |s, tx| remove_choice_as_drawn(s, window, now, 2, tx));
    assert_eq!(form(&rt).choices().len(), 2);

    rt.update(move |s, tx| open_defaults_as_drawn(s, earlier, tx));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().menu.is_none());
    rt.update(move |s, tx| open_defaults_as_drawn(s, now, tx));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().menu.is_some());
    rt.update(|s, _| *s.windows.get_mut(FIRST).menu = None);

    rt.update(move |s, _| set_default_as_drawn(s, window, earlier, 1));
    assert_eq!(form(&rt).default_choice(), Some(0));
    rt.update(move |s, _| set_default_as_drawn(s, window, now, 1));
    assert_eq!(form(&rt).default_choice(), Some(1));

    rt.update(move |s, tx| submit_as_drawn(s, window, earlier, tx));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_some());
    assert_eq!(editor(&rt).options.own(), Some(&[][..]));
    rt.update(move |s, tx| submit_as_drawn(s, window, now, tx));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_none());
    assert_eq!(editor(&rt).options.own().unwrap()[0].title, "Size");
}

/// The main button acts only while the editor's options are as they were
/// when the dialog opened: changed since, the dialog's option isn't added.
#[test]
fn the_main_button_drawn_before_the_options_changed_adds_nothing() {
    let mut rt = scene("persona-editor-option-edit", SIZE);
    let token = token(&rt);
    let window = rt.state.windows.first_id();
    rt.update(move |s, _| {
        let editor = crate::dialog::persona_editor::held_mut(s, window, token).unwrap();
        let mut form = alfonso_core::panes::persona_template::options::Form::new();
        form.set_title("Tone");
        form.set_id("tone");
        for (at, (title, id)) in [("Warm", "warm"), ("Plain", "plain")].iter().enumerate() {
            form.set_choice_title(at, title);
            form.set_choice_id(at, id);
        }
        editor.options.apply(&form).unwrap();
    });
    let changed = editor(&rt).options.clone();
    rt.update(move |s, tx| submit_as_drawn(s, window, token, tx));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_some(), "the dialog stays open");
    assert_eq!(editor(&rt).options, changed, "Answer length isn't added");
}

// --- Pictures for design-check ------------------------------------------------------

/// The window sizes, in points, and the scale of their pictures.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
const SCALE: f32 = 2.;

/// Draws the options, option-edit, unused and inherited states at each of these
/// sizes into `$PERSONA_PICTURES/<state>-<width>`: the picture as PNG, and as
/// JSON the words and box, in points, of each line of text, for a script to
/// make design-check's frames from. Then long words in every place a name goes,
/// at the narrowest size, to look at. Run by hand, on a computer with a
/// graphics device.
#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn picture_each_options_state() {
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
        for state in ["options", "option-edit", "unused", "inherited"] {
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
            let words: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|element| !element.exiting)
                .filter_map(|element| {
                    // A choice's remove button is drawn as a glyph, not text; count it as ×.
                    let removes = element.key.as_deref().is_some_and(|key| {
                        key.starts_with("persona-options-") && key.ends_with("-remove")
                    });
                    let text = element
                        .text
                        .clone()
                        .or_else(|| removes.then(|| "\u{d7}".to_owned()))?;
                    let [x, y, w, h] = element.visible;
                    (w > 0. && h > 0.)
                        .then(|| json!({"text": text, "x": x, "y": y, "w": w, "h": h}))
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

    // Long words in every place a name goes: an option's title, its
    // choices and the base's option, in the tab and in the dialog, at the
    // narrowest size.
    let (width, height) = SIZES[0];
    let long = |what: &str| {
        format!("{what} with a remarkably long name that keeps going well past its row")
    };
    let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
    for state in ["unused", "option-edit", "inherited"] {
        let scene = scene_named(state);
        let mut rt = window_at_scale((width, height), SCALE);
        let (title, choice_title) = (long("An option"), long("A choice"));
        rt.update(move |s, _| {
            scene(s);
            let window = s.windows.get_mut(FIRST);
            let dialogs = window
                .dialog
                .iter_mut()
                .chain(window.covered_dialogs.iter_mut().map(|(dialog, _)| dialog));
            for dialog in dialogs {
                match dialog {
                    Dialog::PersonaEditor(opened) => {
                        long_names(&mut opened.options, &title, &choice_title);
                    }
                    Dialog::PersonaOptions(opened) => {
                        opened.title = rune::TextEdit::new(&title);
                        opened.form.set_title(&title);
                        opened.choices[0].title = rune::TextEdit::new(&choice_title);
                        opened.form.set_choice_title(0, &choice_title);
                    }
                    _ => {}
                }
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

/// Long names for the persona's own options and its base's, for the
/// picture of long words.
fn long_names(
    options: &mut alfonso_core::panes::persona_template::options::Options,
    title: &str,
    choice_title: &str,
) {
    use alfonso_core::panes::persona_template::options::{BaseOption, Form, Inherited};
    if let Some(own) = options.own().and_then(|own| own.first().cloned()) {
        let mut form = Form::of(&own);
        form.set_title(title);
        form.set_choice_title(0, choice_title);
        options.apply(&form).unwrap();
    }
    if let Some(inherited) = options.inherited(None).cloned() {
        let groups = inherited.groups();
        let base = groups[0].options[0];
        options.set_inherited(Some(Inherited::new(
            inherited.of().clone(),
            vec![BaseOption {
                title: title.into(),
                choices: vec![choice_title.into(), base.choices[1].clone()],
                ..base.clone()
            }],
        )));
    }
}

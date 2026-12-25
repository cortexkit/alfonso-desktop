//! The persona editor's frame and Overview in a window: what each way in
//! shows, typing and picking into the draft, the keyboard, and changes
//! that reach an editor opened again since they were drawn.

use alfonso_core::panes::persona_authoring::{ComputerId, OpeningToken};
use alfonso_core::panes::persona_editor::draft::{
    FOR_HIRING_AND_QUICK_SESSIONS, FOR_HIRING_ONLY, Field, INHERITED_ALONGSIDE,
    START_WITH_INSTRUCTIONS, alfonso_base,
};
use alfonso_core::panes::persona_editor::{
    COPIED_FROM, CREATE, Entry, Origin, Press, REVIEW_CHANGES, SAVE_COPY, Start, Tab,
};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::overview::{edited_as_drawn, open_bases_as_drawn, pick_base_as_drawn};
use super::{Opened, pick_tab};
use crate::dialog::Dialog;
use crate::panes::catalog::personas::HERE;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::{click, rect_of, settle};
use crate::state::{App, FIRST};

const SIZE: (f32, f32) = (1280., 800.);

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
}

fn editor(rt: &Runtime<App>) -> &Opened {
    match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::PersonaEditor(opened)) => opened,
        _ => panic!("the editor is open"),
    }
}

fn editor_mut(s: &mut App) -> &mut Opened {
    match s.windows.get_mut(FIRST).dialog.as_mut() {
        Some(Dialog::PersonaEditor(opened)) => opened,
        _ => panic!("the editor is open"),
    }
}

fn token(rt: &Runtime<App>) -> OpeningToken {
    editor(rt).token()
}

fn key_of(rt: &Runtime<App>, field: Field) -> String {
    format!("persona-editor-{}-{}", token(rt).0, field.words())
}

fn key(rt: &mut Runtime<App>, key: Key) {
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

/// The Catalog's update scene with a new editor opened over it on `start`.
fn opened_on(start: Start) -> Runtime<App> {
    let mut rt = scene("persona-editor-update", SIZE);
    rt.update(move |s, _| {
        let entry = Entry {
            start,
            computer: ComputerId::new(HERE),
            generation: s.data.persona_list.generation,
            origin: Origin::Catalog,
        };
        super::open(s, FIRST, entry, Some("Studio".into()), String::new());
    });
    settle(&mut rt, 2);
    rt
}

/// Each way in has its title, its main button and the computer at the
/// foot, over the same six tabs.
#[test]
fn each_way_in_names_its_main_button_and_the_computer() {
    for (state, title, action) in [
        ("persona-editor-fork", "Fork Code", SAVE_COPY),
        ("persona-editor-created", "New persona", CREATE),
        ("persona-editor-extended", "New persona", CREATE),
        (
            "persona-editor-instructions",
            "Edit Reviewer",
            REVIEW_CHANGES,
        ),
    ] {
        let rt = scene(state, SIZE);
        assert!(shows(&rt, title), "{state}: {title}");
        assert!(shows(&rt, action), "{state}: {action}");
        assert!(shows(&rt, "Private on Studio"), "{state}");
        for tab in Tab::ALL {
            assert!(shows(&rt, tab.words()), "{state}: {}", tab.words());
        }
    }
}

/// A new persona builds on nothing, for hiring and quick sessions; built on
/// Fonso base it is for hiring only and its inherited parts come along.
#[test]
fn a_new_persona_says_what_its_base_makes_it_available_for() {
    let rt = scene("persona-editor-created", SIZE);
    assert!(shows(&rt, "None"));
    assert!(shows(&rt, FOR_HIRING_AND_QUICK_SESSIONS));
    assert!(shows(&rt, START_WITH_INSTRUCTIONS));
    // A new persona has no source; the Catalog's card behind may still
    // show its own Copied from.
    assert!(editor(&rt).draft().copied().is_none());
    assert_eq!(editor(&rt).draft().builds_on(), Some(None));

    let rt = scene("persona-editor-extended", SIZE);
    assert!(shows(&rt, "Fonso base  \u{b7}  @cortexkit/persona-base"));
    assert!(shows(&rt, FOR_HIRING_ONLY));
    assert!(shows(&rt, INHERITED_ALONGSIDE));
    assert!(!shows(&rt, START_WITH_INSTRUCTIONS));
}

/// A copy of an installed release names it, says it won't follow it, and
/// changes only its title and name. The sample's installed Code is not
/// the Catalog's latest, so its summary isn't known, and the Catalog never
/// says what a persona builds on.
#[test]
fn a_copy_names_its_source_and_keeps_its_summary_and_base() {
    let rt = scene("persona-editor-fork", SIZE);
    assert!(shows(&rt, COPIED_FROM));
    assert!(shows(&rt, "@cortexkit/persona-code  \u{b7}  2.0.0"));
    assert!(shows(
        &rt,
        "This is an independent copy. Updates to Code will not change it."
    ));
    let draft = editor(&rt).draft();
    assert_eq!(draft.text(Field::Title), Some("Reviewer"));
    assert_eq!(draft.text(Field::Name), Some("persona-reviewer"));
    assert_eq!(draft.text(Field::Summary), None);
    assert_eq!(draft.builds_on(), None);
    assert!(rect_of(&rt, &key_of(&rt, Field::Title)).is_some());
    assert!(rect_of(&rt, &key_of(&rt, Field::Name)).is_some());
    // Summary and Builds on are values, not controls.
    assert!(rect_of(&rt, &key_of(&rt, Field::Summary)).is_none());
    assert!(rect_of(&rt, &key_of(&rt, Field::BuildsOn)).is_none());
    assert!(!shows(&rt, FOR_HIRING_AND_QUICK_SESSIONS));
}

/// A copy of a private persona keeps the summary and base its row in the
/// Catalog's list gives.
#[test]
fn a_copy_of_a_private_persona_shows_its_listed_summary_and_base() {
    let mut rt = scene("persona-editor-private", SIZE);
    let pane = rt
        .state
        .windows
        .scene()
        .view
        .root
        .panes()
        .iter()
        .find(|(_, kind)| *kind == crate::views::Component::Package)
        .map(|(id, _)| *id)
        .expect("the Catalog place shows its side");
    let fork = crate::panes::catalog::personas::button_key(pane, Press::Fork);
    let rect = rect_of(&rt, &fork).expect("Fork… is drawn");
    click(&mut rt, rect);
    settle(&mut rt, 2);
    let draft = editor(&rt).draft();
    let row = rt.state.data.persona_list.list().unwrap().rows()[0].clone();
    assert_eq!(draft.text(Field::Summary), Some(row.description()));
    assert_eq!(draft.builds_on(), row.extends());
    assert_eq!(draft.text(Field::Title), Some(row.title()));
    assert!(shows(&rt, row.description()));
}

/// An edit shows nothing it hasn't read and offers nothing to change.
#[test]
fn an_edit_shows_dashes_until_its_version_is_read() {
    let rt = scene("persona-editor-instructions", SIZE);
    let rt = {
        let mut rt = rt;
        rt.update(|s, _| editor_mut(s).tab = Tab::Overview);
        settle(&mut rt, 2);
        rt
    };
    for field in Field::ALL {
        assert!(rect_of(&rt, &key_of(&rt, field)).is_none(), "{field:?}");
    }
    assert!(shows(&rt, alfonso_core::panes::persona_editor::UNKNOWN));
}

/// Typing in a field changes the draft, by the keyboard alone.
#[test]
fn typing_in_a_field_changes_the_draft() {
    let mut rt = opened_on(Start::New);
    assert_eq!(editor(&rt).draft().text(Field::Title), Some(""));
    for (field, words) in [
        (Field::Title, "Reviewer"),
        (Field::Name, "reviewer"),
        (Field::Summary, "Checks changes."),
    ] {
        let control = key_of(&rt, field);
        focus(&mut rt, control);
        key(&mut rt, Key::Text(words.into()));
        assert_eq!(editor(&rt).draft().text(field), Some(words), "{field:?}");
    }
    assert_eq!(editor(&rt).draft().revision(), 3);
    assert_eq!(
        editor(&rt).draft().slug().map(|slug| slug.local_name()),
        Some("local:persona-reviewer".into())
    );
}

/// The keyboard alone opens Builds on and picks Fonso base.
#[test]
fn the_keyboard_picks_what_a_new_persona_builds_on() {
    let mut rt = opened_on(Start::New);
    let picker = key_of(&rt, Field::BuildsOn);
    focus(&mut rt, picker);
    key(&mut rt, Key::Enter);
    assert!(
        rt.state.windows.first().menu.is_some(),
        "Return opens the choices"
    );
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    assert_eq!(editor(&rt).draft().builds_on(), Some(Some(&alfonso_base())));
    assert!(shows(&rt, FOR_HIRING_ONLY));
    assert!(shows(&rt, INHERITED_ALONGSIDE));
}

/// Tab moves from the tabs through the Overview's fields and picker.
#[test]
fn tab_reaches_every_overview_control() {
    let mut rt = opened_on(Start::New);
    let mut reached = Vec::new();
    for _ in 0..20 {
        key(&mut rt, Key::Tab);
        if let Some(focused) = rt
            .elements()
            .into_iter()
            .find(|e| e.focused && !e.exiting)
            .and_then(|e| e.key)
        {
            reached.push(focused);
        }
    }
    for field in Field::ALL {
        assert!(
            reached.contains(&key_of(&rt, field)),
            "{field:?} in {reached:?}"
        );
    }
    assert!(
        reached.iter().any(|key| key == "persona-editor-cancel"),
        "Cancel in {reached:?}"
    );
}

/// Return on Cancel closes the editor and keeps nothing.
#[test]
fn cancel_closes_the_editor_from_the_keyboard() {
    let mut rt = opened_on(Start::New);
    focus(&mut rt, "persona-editor-cancel".into());
    key(&mut rt, Key::Enter);
    assert!(rt.state.windows.first().dialog.is_none());
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

#[test]
fn persona_discard_escape_keeps_the_same_field_and_selection() {
    let mut rt = opened_on(Start::New);
    let field = key_of(&rt, Field::Title);
    focus(&mut rt, field.clone());
    key(&mut rt, Key::Text("Field notes".into()));
    key(&mut rt, Key::Left);
    let opened = token(&rt);
    let selection = editor(&rt).edits.get(Field::Title).unwrap().range();
    key(&mut rt, Key::Escape);
    assert!(shows(&rt, "Discard this persona?"));
    assert_eq!(focused(&rt).as_deref(), Some(super::discard::KEEP));
    key(&mut rt, Key::Escape);
    assert_eq!(token(&rt), opened);
    assert_eq!(focused(&rt), Some(field));
    assert_eq!(
        editor(&rt).edits.get(Field::Title).unwrap().range(),
        selection
    );
    assert_eq!(editor(&rt).draft.text(Field::Title), Some("Field notes"));
}

#[test]
fn persona_discard_cancel_and_close_ask_but_a_restored_text_does_not() {
    for button in ["persona-editor-cancel", crate::dialog::CLOSE_BUTTON] {
        let mut rt = opened_on(Start::New);
        let field = key_of(&rt, Field::Title);
        focus(&mut rt, field);
        key(&mut rt, Key::Text("x".into()));
        let close = rect_of(&rt, button).expect("close control");
        click(&mut rt, close);
        settle(&mut rt, 2);
        assert!(shows(&rt, "Discard this persona?"), "{button}");
        key(&mut rt, Key::Enter);
        assert!(matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::PersonaEditor(_))
        ));
        let field = key_of(&rt, Field::Title);
        focus(&mut rt, field);
        key(&mut rt, Key::Backspace);
        key(&mut rt, Key::Escape);
        assert!(rt.state.windows.first().dialog.is_none());
    }
}

#[test]
fn persona_discard_can_close_both_the_question_and_the_editor() {
    let mut rt = scene("persona-editor-discard-edit", SIZE);
    assert!(shows(&rt, "Discard your changes?"));
    let discard = rect_of(&rt, super::discard::DISCARD).expect("Discard button");
    click(&mut rt, discard);
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(rt.state.windows.first().covered_dialogs.is_empty());
}

/// A field's change, a pick from Builds on, the opening of its menu and a
/// tab's press each act only on the opening they were drawn for: one that
/// reaches an editor opened again since changes nothing.
#[test]
fn changes_drawn_for_an_earlier_opening_change_nothing() {
    let mut rt = opened_on(Start::New);
    let earlier = token(&rt);
    rt.update(|s, _| {
        let entry = Entry {
            start: Start::New,
            computer: ComputerId::new(HERE),
            generation: s.data.persona_list.generation,
            origin: Origin::Catalog,
        };
        super::open(s, FIRST, entry, Some("Studio".into()), String::new());
    });
    settle(&mut rt, 2);
    let now = token(&rt);
    assert_ne!(earlier, now);
    let window = rt.state.windows.first_id();

    // Rune put typed words into the field's editor.
    rt.update(|s, _| editor_mut(s).edits.title.text = "Typed".into());
    rt.update(move |s, _| edited_as_drawn(s, window, earlier, Field::Title));
    assert_eq!(editor(&rt).draft().text(Field::Title), Some(""));
    rt.update(move |s, _| edited_as_drawn(s, window, now, Field::Title));
    assert_eq!(editor(&rt).draft().text(Field::Title), Some("Typed"));

    rt.update(move |s, _| pick_base_as_drawn(s, window, earlier, Some(alfonso_base())));
    assert_eq!(editor(&rt).draft().builds_on(), Some(None));
    rt.update(move |s, _| pick_base_as_drawn(s, window, now, Some(alfonso_base())));
    assert_eq!(editor(&rt).draft().builds_on(), Some(Some(&alfonso_base())));

    rt.update(move |s, tx| open_bases_as_drawn(s, earlier, tx));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().menu.is_none());
    rt.update(move |s, tx| open_bases_as_drawn(s, now, tx));
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().menu.is_some());

    rt.update(move |s, _| pick_tab(s, window, earlier, Tab::Options));
    assert_eq!(editor(&rt).tab(), Tab::Overview);
    rt.update(move |s, _| pick_tab(s, window, now, Tab::Options));
    assert_eq!(editor(&rt).tab(), Tab::Options);
}

// --- Pictures for crates/design-check ---

/// The window sizes, in points, and the scale of their pictures.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
const SCALE: f32 = 2.;

/// Draws the Overview's states at each size into
/// `$PERSONA_PICTURES/<state>-<width>`: the picture as PNG, and as JSON the
/// words and box, in points, of each line of text, for a script to make
/// `crates/design-check` frames from. Run by hand, on a computer with a
/// graphics device.
#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn picture_each_overview_state() {
    use crate::screen_tests::gpu::Pictures;
    use crate::screen_tests::window_at_scale;
    use serde_json::json;

    let dir = std::path::PathBuf::from(
        std::env::var_os("PERSONA_PICTURES").expect("PERSONA_PICTURES names a folder"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let states = ["fork", "created", "extended"];
    for (width, height) in SIZES {
        let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
        for state in states {
            let scene = super::scenes::SCENES
                .iter()
                .find(|(name, _)| *name == format!("persona-editor-{state}"))
                .map(|(_, scene)| *scene)
                .unwrap();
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
                    let text = element.text.clone()?;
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

    // Long words in every place a name or a title goes, at the narrowest
    // size, to look at: each must give way inside its row.
    let (width, height) = SIZES[0];
    let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
    let mut rt = window_at_scale((width, height), SCALE);
    rt.update(|s, _| {
        crate::panes::catalog::persona_scenes::update(s);
        let long = "An unusually long persona title that keeps going well past the field";
        let entry = Entry {
            start: Start::ForkCatalog {
                release: alfonso_core::wire::persona_authoring::private::ForkedFrom {
                    name: alfonso_core::wire::persona_authoring::PackageName::parse(
                        "@cortexkit/persona-with-a-very-long-package-name-that-goes-on-and-on",
                    )
                    .unwrap(),
                    version: alfonso_core::wire::persona_authoring::ExactVersion::parse(
                        "12.345.6789",
                    )
                    .unwrap(),
                },
                title: long.into(),
            },
            computer: ComputerId::new(HERE),
            generation: s.data.persona_list.generation,
            origin: Origin::Catalog,
        };
        let window = s.windows.first_id();
        let opened = super::opened_over(
            s,
            window,
            entry,
            Some("A computer with a remarkably long name indeed".into()),
            String::new(),
        )
        .typed(Field::Name, &"long-name-".repeat(12));
        s.open_dialog(window, Dialog::PersonaEditor(Box::new(opened)));
    });
    settle(&mut rt, 4);
    let rgba = pictures.capture(&mut rt);
    rune::render::write_png(
        &dir.join("long-980.png"),
        (width * SCALE) as u32,
        (height * SCALE) as u32,
        &rgba,
    )
    .unwrap();
}

//! The persona editor's frame and Overview in a window: what each way in
//! shows, typing and picking into the draft, the keyboard, and changes
//! that reach an editor opened again since they were drawn.

use alfonso_core::panes::persona_authoring::{ComputerId, OpeningToken};
use alfonso_core::panes::persona_editor::draft::{
    FOR_HIRING_AND_QUICK_SESSIONS, FOR_HIRING_ONLY, Field, alfonso_base,
};
use alfonso_core::panes::persona_editor::{
    CREATE, Entry, Origin, Press, REVIEW_CHANGES, SAVE_COPY, Start, Tab,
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

/// Each way in has its own title and main button, over the same five tabs.
#[test]
fn each_way_in_names_its_main_button_and_has_five_tabs() {
    for (state, title, action) in [
        ("persona-editor-fork", "Make a copy of Code", SAVE_COPY),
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
    // A new persona has no source; the Catalog's card behind may still
    // show its own Copied from.
    assert!(editor(&rt).draft().copied().is_none());
    assert_eq!(editor(&rt).draft().builds_on(), Some(None));

    let rt = scene("persona-editor-extended", SIZE);
    assert!(shows(&rt, "Fonso base"));
    assert!(shows(&rt, FOR_HIRING_ONLY));
}

/// A copy of an installed release names it, says it won't follow it, and
/// changes only its title and name. The sample's installed Code is not
/// the Catalog's latest, so its summary isn't known, and the Catalog never
/// says what a persona builds on.
#[test]
fn a_copy_names_its_source_and_keeps_its_summary_and_base() {
    let rt = scene("persona-editor-fork", SIZE);
    assert!(shows(&rt, "Changes to this copy won’t affect Code."));
    let draft = editor(&rt).draft();
    assert_eq!(draft.text(Field::Title), Some("Code copy"));
    assert_eq!(draft.text(Field::Summary), None);
    assert_eq!(draft.builds_on(), None);
    assert!(rect_of(&rt, &key_of(&rt, Field::Title)).is_some());
    assert_eq!(editor(&rt).edits.title.range(), (0, "Code copy".len()));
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
    let rect = rect_of(&rt, &fork).expect("Make a copy… is drawn");
    click(&mut rt, rect);
    settle(&mut rt, 2);
    let draft = editor(&rt).draft();
    let row = rt.state.data.persona_list.list().unwrap().rows()[0].clone();
    assert_eq!(draft.text(Field::Summary), Some(row.description()));
    assert_eq!(draft.builds_on(), row.extends());
    assert_eq!(
        draft.text(Field::Title),
        Some(format!("{} copy", row.title()).as_str())
    );
    assert!(shows(&rt, row.description()));
}

/// An edit shows nothing it hasn't read and offers nothing to change.
#[test]
fn an_edit_shows_dashes_until_its_version_is_read() {
    let rt = scene("persona-editor-instructions", SIZE);
    let rt = {
        let mut rt = rt;
        rt.update(|s, _| editor_mut(s).tab = Tab::Persona);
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
        (Field::Summary, "Checks changes."),
    ] {
        let control = key_of(&rt, field);
        focus(&mut rt, control);
        key(&mut rt, Key::Text(words.into()));
        assert_eq!(editor(&rt).draft().text(field), Some(words), "{field:?}");
    }
    assert_eq!(editor(&rt).draft().revision(), 2);
    assert_eq!(
        editor(&rt).draft().slug().map(|slug| slug.local_name()),
        Some("local:persona-reviewer".into())
    );
}

#[test]
fn persona_copy_name_is_selected_and_replaced_by_typing() {
    let mut rt = scene("persona-copy", SIZE);
    let name = key_of(&rt, Field::Title);
    assert_eq!(focused(&rt), Some(name));
    key(&mut rt, Key::Text("Morning assistant".into()));
    assert_eq!(
        editor(&rt).draft().text(Field::Title),
        Some("Morning assistant")
    );
    assert_eq!(
        editor(&rt).draft().slug().unwrap().as_str(),
        "morning-assistant"
    );
}

#[test]
fn persona_duplicate_of_an_installed_name_stays_below_name_and_cannot_save() {
    let mut rt = scene("persona-copy", SIZE);
    let name = key_of(&rt, Field::Title);
    focus(&mut rt, name);
    key(&mut rt, Key::Text(" CODE ".into()));
    assert!(shows(
        &rt,
        alfonso_core::panes::persona_editor::names::DUPLICATE
    ));
    let opening = token(&rt);
    let window = rt.state.windows.first_id();
    rt.update(move |s, tx| {
        crate::dialog::persona_save::main_pressed_as_drawn(s, window, opening, tx)
    });
    settle(&mut rt, 2);
    assert_eq!(
        editor(&rt).token(),
        opening,
        "the duplicate didn’t open a save step"
    );
}

#[test]
fn persona_and_advanced_edit_the_same_instructions() {
    let mut rt = scene("persona-copy", SIZE);
    let opening = token(&rt);
    let instructions = crate::dialog::persona_instructions::field_key(opening);
    focus(&mut rt, instructions.clone());
    key(&mut rt, Key::Text("More words. ".into()));
    let typed = editor(&rt).instructions.rules.text().unwrap().to_owned();
    assert!(typed.contains("More words."));
    let window = rt.state.windows.first_id();
    rt.update(move |s, _| pick_tab(s, window, opening, Tab::Advanced));
    settle(&mut rt, 2);
    assert!(shows(&rt, "Instruction template"));
    focus(&mut rt, instructions);
    key(&mut rt, Key::Text("Another line. ".into()));
    rt.update(move |s, _| pick_tab(s, window, opening, Tab::Persona));
    settle(&mut rt, 2);
    let words = editor(&rt).instructions.rules.text().unwrap();
    assert!(words.contains("More words.") && words.contains("Another line."));
}

/// The keyboard alone opens Builds on and picks Fonso base.
#[test]
fn the_keyboard_picks_what_a_new_persona_builds_on() {
    let mut rt = opened_on(Start::New);
    rt.update(|s, _| editor_mut(s).tab = Tab::Advanced);
    settle(&mut rt, 2);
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
    for field in [Field::Title, Field::Summary] {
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
    assert_eq!(focused(&rt).as_deref(), Some(crate::dialog::discard::KEEP));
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
    let discard = rect_of(&rt, crate::dialog::discard::DISCARD).expect("Discard button");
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

    rt.update(move |s, _| pick_tab(s, window, earlier, Tab::Advanced));
    assert_eq!(editor(&rt).tab(), Tab::Persona);
    rt.update(move |s, _| pick_tab(s, window, now, Tab::Advanced));
    assert_eq!(editor(&rt).tab(), Tab::Advanced);
}

// --- Pictures for crates/design-check ---

fn watch_row(name: &str, digest: &str, title: &str) -> serde_json::Value {
    let local = format!("local:persona-{name}");
    serde_json::json!({
        "created_at_ms": 0, "updated_at_ms": 0, "description": "A private persona.",
        "digest": digest, "id": local, "name": local, "latest": true,
        "lineage": format!("lineage-{name}"), "extends": null, "forked_from": null,
        "selectable": true, "selector": {"package": local, "version": digest},
        "slot": format!("{local}@{digest}"), "source": {"digest": digest, "kind": "local"},
        "title": title, "version": 1, "used_by": {"agents": [], "slots": []},
    })
}

/// A frame from `persona.list_watch` arriving while the person types in an
/// open editor: the watch's list enters the opening, and the text field's
/// text, cursor and selection, the draft and the read basis stay exactly as
/// they were. An equal second frame writes nothing to the dialog or list cells.
#[test]
fn a_watch_frame_does_not_disturb_typed_text_cursor_or_basis() {
    use alfonso_core::wire::persona_authoring::private::read_reply;
    use alfonso_core::wire::{Link, Op};

    let slot = crate::panes::catalog::persona_scenes::reviewer();
    let list = crate::panes::catalog::persona_scenes::private_list();
    let read_body = serde_json::to_vec(&serde_json::json!({"result": {
        "body": {
            "capabilities": [], "flows": [], "options": [], "prompt": "prompt.md", "skills": [],
        },
        "created_at_ms": 0, "digest": slot.digest.as_str(), "edited_from": null, "extends": null,
        "forked_from": null, "latest": true, "lineage": "<lineage>",
        "message_tool_snapshot": {}, "name": "local:persona-reviewer",
        "prompt": crate::dialog::persona_instructions::REVIEWER_PROMPT,
        "requires": {"packages": {}}, "summary": "Checks changes against project guidelines.",
        "title": "Reviewer", "updated_at_ms": 0, "version": 1,
    }}))
    .unwrap();
    let read = read_reply(&slot.digest, Ok(&read_body)).unwrap();

    let mut rt = scene("persona-editor-instructions", SIZE);
    let token = token(&rt);
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        pick_tab(s, window, token, Tab::Persona);
        // Bring this computer's link up and follow it in open editors before
        // loading what the editor edits, so its opening is on the live count.
        *s.data.link = Link::Connected {
            modules: 1,
            ready: 1,
        };
        crate::source::persona_list::poll(s, true);
    });
    settle(&mut rt, 4);
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        crate::dialog::persona_save::source::land_scene(s, window, token, list, read);
    });
    settle(&mut rt, 4);

    // Type into Summary and leave a non-empty selection inside it.
    let summary_key = key_of(&rt, Field::Summary);
    focus(&mut rt, summary_key.clone());
    rt.key(KeyEvent {
        key: Key::Text(" Extra words".into()),
        mods: Mods::default(),
    });
    settle(&mut rt, 2);
    for _ in 0..2 {
        key(&mut rt, Key::Left);
    }
    for _ in 0..3 {
        rt.key(KeyEvent {
            key: Key::Left,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        });
        settle(&mut rt, 2);
    }

    let read_field = |rt: &Runtime<App>| {
        let edit = editor(rt).edits.get(Field::Summary).unwrap();
        let element = rt
            .elements()
            .into_iter()
            .find(|element| element.focused && !element.exiting && element.edit_range.is_some())
            .expect("the summary field has focus and a caret range");
        (
            edit.text.clone(),
            (edit.anchor, edit.focus),
            element.edit_range.unwrap(),
            element.caret,
        )
    };
    let text_before = read_field(&rt);
    assert_ne!(text_before.2[0], text_before.2[1], "selection is non-empty");

    let read_basis = |rt: &Runtime<App>| {
        let editor = editor(rt);
        let owner = &rt.state.data.persona_list.owner;
        let eligible = editor
            .opening
            .may_edit(owner)
            .expect("edit is backed before the watch frame");
        (
            editor.draft().revision(),
            editor.opening.revision(),
            eligible.slot().clone(),
            eligible.version(),
            eligible.replaces(),
            editor.opening.loaded().map(|b| b.slot().clone()),
        )
    };
    let basis_before = read_basis(&rt);

    // A changed list pushed by the watch: Reviewer plus a second persona.
    let digest_b = "b2".repeat(32);
    let rows = vec![
        watch_row("reviewer", slot.digest.as_str(), "Reviewer"),
        watch_row("notes", &digest_b, "Notes"),
    ];
    let list_bytes =
        serde_json::to_vec(&serde_json::json!({"result": {"personas": rows.clone()}})).unwrap();
    let frame = serde_json::json!({
        "frame": "snapshot",
        "digest": "c3d4e5",
        "body": {"personas": rows},
    });

    let first_frame = frame.clone();
    rt.update(move |s, _| {
        s.data.persona_list.calls = Some(Box::new(move |op, _| {
            assert_eq!(op, Op::CorePersonaList);
            Ok(list_bytes.clone())
        }));
        crate::source::persona_list::poll(s, true);
        crate::source::persona_list::watch::play_frame_for_test(s, &first_frame);
    });
    settle(&mut rt, 6);

    assert_eq!(editor(&rt).token(), token, "editor still open");
    assert_eq!(read_field(&rt), text_before, "typed text and cursor kept");
    assert_eq!(read_basis(&rt), basis_before, "draft and read basis kept");
    assert_eq!(
        editor(&rt).opening.list().map(|l| l.rows().len()),
        Some(2),
        "watch's list entered the editor's opening"
    );

    let dialog_version = crate::shown::Shown::version(&rt.state.windows.get(FIRST).dialog);
    let list_version = crate::shown::Shown::version(&rt.state.data.persona_list);
    let equal_frame = frame.clone();
    rt.update(move |s, _| {
        crate::source::persona_list::watch::play_frame_for_test(s, &equal_frame);
    });
    settle(&mut rt, 4);
    assert_eq!(
        read_field(&rt),
        text_before,
        "typed text and cursor still kept"
    );
    assert_eq!(
        crate::shown::Shown::version(&rt.state.windows.get(FIRST).dialog),
        dialog_version,
        "equal frame wrote no dialog cell"
    );
    assert_eq!(
        crate::shown::Shown::version(&rt.state.data.persona_list),
        list_version,
        "equal frame wrote no list cell"
    );
}

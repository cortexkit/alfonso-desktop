//! Settings' commands share the Ask dialog's flat face: the height their
//! place calls for, the fill, border and ink of their emphasis, and the
//! shared hover and pressed fills. A click still moves the keyboard onto
//! the command, as Settings' buttons always have, and Setup's commands
//! take Return and Space from the keyboard.

use alfonso_core::gate::Gate;
use alfonso_core::setup::inputs::Entry;
use rune::{Color, ElementInfo};
use serde_json::json;

use super::*;
use crate::source::setup::Recording;
use crate::ui::scale::{CONTROL_REGULAR, CONTROL_SMALL};

const SIZE: (f32, f32) = (1280., 800.);
const NARROW: (f32, f32) = (980., 640.);

/// Settings' commands, by their keys or the start of them.
const COMMANDS: &[&str] = &[
    review::DISCARD,
    review::REVIEW,
    review::SHOW_THERE,
    "settings-safety-apply",
    "settings-safety-undo",
    "settings-check-again-",
    "settings-check-retry-",
    "settings-setup-",
    "settings-json-done-",
    "settings-json-cancel-",
];

fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let (_, show) = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"));
    rt.update(|s, _| {
        // Nothing a press here could start passes the gate.
        s.windows.first_mut().gate.look_only();
        show(s);
    });
    settle(&mut rt, 6);
    rt
}

/// A form with one setting written as JSON, and its editor open.
fn json_editor() -> Runtime<App> {
    let mut rt = edits::data_form(
        "value",
        json!({"x-ck-kind": "json", "type": "object"}),
        json!({"first": 1}),
    );
    let edit = edits::value(&rt, "/value");
    assert_face(&rt, &edit, plain(&rt, CONTROL_SMALL));
    edits::enter(&mut rt, &edit);
    rt
}

/// A command's face: its height, the fill at rest, its border and the ink
/// of its words.
struct Face {
    height: f32,
    fill: Color,
    border: Option<Color>,
    ink: Color,
}

fn primary(rt: &Runtime<App>, height: f32) -> Face {
    let p = &rt.state.palette;
    Face {
        height,
        fill: p.main_fill,
        border: None,
        ink: p.main_ink,
    }
}

fn plain(rt: &Runtime<App>, height: f32) -> Face {
    let p = &rt.state.palette;
    Face {
        height,
        fill: p.sheet,
        border: Some(p.action_rule),
        ink: p.ink,
    }
}

/// The full key of the first command drawn whose key starts with `start`.
#[track_caller]
fn key_of(rt: &Runtime<App>, start: &str) -> String {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "button")
        .find_map(|e| e.key.filter(|key| key.starts_with(start)))
        .unwrap_or_else(|| panic!("no command {start}… is drawn"))
}

/// The command keyed `key` and the words drawn in it.
#[track_caller]
fn command(rt: &Runtime<App>, key: &str) -> (ElementInfo, ElementInfo) {
    let mut elements = rt.elements();
    let at = elements
        .iter()
        .position(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"));
    let words = elements
        .iter()
        .position(|e| e.parent == Some(at) && e.text.is_some())
        .unwrap_or_else(|| panic!("{key} draws no words"));
    // Words come after the button that holds them, so taking them first
    // leaves the button where it was.
    assert!(words > at);
    let words = elements.swap_remove(words);
    (elements.swap_remove(at), words)
}

#[track_caller]
fn assert_face(rt: &Runtime<App>, key: &str, face: Face) -> ElementInfo {
    let (button, words) = command(rt, key);
    assert_eq!(button.role, "button", "{key}");
    assert_eq!(button.rect[3], face.height, "{key}: height");
    assert_eq!(button.effective_fill, Some(face.fill), "{key}: fill");
    assert_eq!(button.border_color, face.border, "{key}: border");
    assert_eq!(words.text_color, Some(face.ink), "{key}: ink");
    assert_words_inside(key, &button, &words);
    button
}

#[track_caller]
fn assert_words_inside(key: &str, button: &ElementInfo, words: &ElementInfo) {
    let [x, _, w, _] = button.rect;
    assert!(
        words.rect[0] >= x && words.rect[0] + words.rect[2] <= x + w + 0.5,
        "{key}: its words {:?} stand outside its face {:?}",
        words.rect,
        button.rect
    );
}

/// Presses the pointer on `key` and waits for its pressed fill to ease in.
fn press_down(rt: &mut Runtime<App>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = command(rt, key).0.rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    settle(rt, 2);
    rt.pointer_down(x, y);
    for _ in 0..60 {
        if command(rt, key).0.press >= 1. {
            break;
        }
        rt.frame(1. / 60.);
    }
    (x, y)
}

#[test]
fn the_path_picker_keeps_the_shared_compact_width_even_beside_a_long_path() {
    use crate::ui::action::{self, Size, Weight};

    for (path, caption) in [
        (String::new(), "Choose…"),
        ("/long-folder".repeat(60), "Change…"),
    ] {
        let rt = edits::data_form(
            "folder",
            json!({"x-ck-kind":"path", "x-ck-path":"folder", "type":"string"}),
            json!(path),
        );
        let key = edits::value(&rt, "/folder");
        let (button, text) = command(&rt, &key);
        assert_eq!(text.text.as_deref(), Some(caption));
        let (_, width) = action::draw(
            &rt.state.palette,
            caption,
            Weight::Plain,
            Size::Compact,
            None,
            280.,
        );
        assert_eq!(button.rect[2], width, "{caption}");
        assert_eq!(
            button.visible[2], width,
            "{caption}: {:?} visible {:?}",
            button.rect, button.visible
        );
        assert!(!text.text_cut);
    }
}

#[test]
fn settings_commands_draw_the_flat_face_where_they_stand() {
    // After an edit, Review… is the primary action and Discard stays plain.
    let changed = scene("settings-changed", SIZE);
    let review = assert_face(&changed, review::REVIEW, primary(&changed, CONTROL_REGULAR));
    assert_eq!(review.label.as_deref(), Some("Review…"));
    let discard = assert_face(&changed, review::DISCARD, plain(&changed, CONTROL_REGULAR));
    assert_eq!(discard.label.as_deref(), Some("Discard"));

    let careful = scene("settings-safety-custom-careful", SIZE);
    assert_face(
        &careful,
        "settings-safety-apply",
        primary(&careful, CONTROL_REGULAR),
    );
    // Undo stands beside the status it would take back.
    let undo = scene("settings-safety-changed", SIZE);
    assert_face(&undo, "settings-safety-undo", plain(&undo, CONTROL_SMALL));

    let check = scene("settings-check-task", SIZE);
    let again = key_of(&check, "settings-check-again-");
    assert_face(&check, &again, plain(&check, CONTROL_SMALL));

    let setup = scene("settings-setup", SIZE);
    for entry in [Entry::Choose, Entry::RunAgain] {
        let key = setup_page::button_key(entry);
        let (_, words) = command(&setup, key);
        let button = assert_face(&setup, key, plain(&setup, CONTROL_SMALL));
        assert_eq!(button.label, words.text, "{key}: spoken as drawn");
    }

    let editor = json_editor();
    for start in ["settings-json-done-", "settings-json-cancel-"] {
        let key = key_of(&editor, start);
        assert_face(&editor, &key, plain(&editor, CONTROL_REGULAR));
    }
}

#[test]
fn settings_commands_show_hover_and_press_and_a_click_moves_the_keyboard_onto_them() {
    let mut rt = scene("settings-changed", SIZE);
    let (hover, pressed) = {
        let p = &rt.state.palette;
        (p.action_hover, p.action_pressed)
    };
    let [x, y, w, h] = command(&rt, review::REVIEW).0.rect;
    rt.pointer_move(x + w / 2., y + h / 2.);
    settle(&mut rt, 2);
    assert_eq!(command(&rt, review::REVIEW).0.effective_fill, Some(hover));
    press_down(&mut rt, review::REVIEW);
    let (button, _) = command(&rt, review::REVIEW);
    assert_eq!(button.effective_fill, Some(pressed));
    assert!(button.focused, "a click left the keyboard where it was");
    // Let go away from it, so the press acts on nothing.
    rt.pointer_move(1., 1.);
    rt.pointer_up(1., 1.);
    settle(&mut rt, 2);

    let mut rt = scene("settings-setup", SIZE);
    let key = setup_page::button_key(Entry::RunAgain);
    let (hover, pressed) = {
        let p = &rt.state.palette;
        (p.sheet_2, p.sheet_3)
    };
    let [x, y, w, h] = command(&rt, key).0.rect;
    rt.pointer_move(x + w / 2., y + h / 2.);
    settle(&mut rt, 2);
    assert_eq!(command(&rt, key).0.effective_fill, Some(hover));
    let (x, y) = press_down(&mut rt, key);
    assert_eq!(command(&rt, key).0.effective_fill, Some(pressed));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    // The gate admitted nothing, so the click started nothing, and the
    // keyboard stays on the button.
    assert_eq!(rt.state.setup_run.invocation, None);
    assert!(command(&rt, key).0.focused);
}

#[test]
fn setup_unfinished_only_offers_continue_for_the_approved_addition() {
    use alfonso_core::stack::Unfinished;

    let subject = |component: &str| Unfinished {
        component: component.into(),
        name: component.into(),
        text: format!("Unfinished sentence for {component}"),
        in_setup: component == "computer_added",
    };
    let mut rt = scene("settings-setup", SIZE);
    rt.update(|s, _| *s.data.unfinished = vec![subject("another_step"), subject("computer_added")]);
    settle(&mut rt, 3);
    let elements = rt.elements();
    assert!(
        elements.iter().any(
            |e| !e.exiting && e.text.as_deref() == Some("Unfinished sentence for another_step")
        )
    );
    let labels: Vec<_> = elements
        .iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key.as_deref())
        .filter(|key| key.starts_with(setup_page::CONTINUE_ADDED))
        .collect();
    assert_eq!(labels, ["settings-setup-continue-added-1"]);
    assert!(
        !elements
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(setup_page::FINISH))
    );
}

#[test]
fn setup_commands_start_from_return_and_space() {
    for (entry, key) in [
        (Entry::RunAgain, Key::Enter),
        (Entry::Choose, Key::Text(" ".into())),
    ] {
        let mut rt = window_of(SIZE);
        rt.update(|s, _| {
            crate::dialog::setup::scenes::settings_setup(s);
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            s.setup_recording = Some(Recording::Stream {
                stdout: crate::dialog::setup::scenes::FULL,
                lines: 3,
                exit: None,
            });
        });
        settle(&mut rt, 6);
        let _ = crate::gate::take_authorized();
        let control = setup_page::button_key(entry);
        rt.update(|_, tx| tx.focus(control, true));
        settle(&mut rt, 2);
        assert!(focused(&rt, control), "{control} took no keyboard");
        push(&mut rt, key.clone());
        let started: Vec<_> = crate::gate::take_authorized()
            .into_iter()
            .map(|op| op.kind)
            .collect();
        assert_eq!(started, ["setup.start"], "{key:?} on {control}");
    }
}

#[test]
fn settings_commands_keep_their_words_inside_at_the_narrowest_window() {
    for name in [
        "settings-changed",
        "settings-review-long",
        "settings-safety-custom-careful",
        "settings-safety-changed",
        "settings-safety-long",
        "settings-check-task",
        "settings-check-failed",
        "settings-check-long",
        "settings-setup",
    ] {
        let rt = scene(name, NARROW);
        let elements = rt.elements();
        let mut seen = 0;
        for (at, button) in elements.iter().enumerate() {
            let Some(key) = button.key.as_deref() else {
                continue;
            };
            if button.exiting
                || button.visible[3] <= 0.
                || !COMMANDS.iter().any(|start| key.starts_with(start))
            {
                continue;
            }
            seen += 1;
            assert_eq!(
                button.visible[2], button.rect[2],
                "{name}: {key} is cut at the side"
            );
            let words = elements
                .iter()
                .find(|e| e.parent == Some(at) && e.text.is_some())
                .unwrap_or_else(|| panic!("{name}: {key} draws no words"));
            assert_words_inside(key, button, words);
        }
        assert!(seen > 0, "{name}: no command is in sight");
    }
}

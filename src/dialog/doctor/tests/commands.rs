//! The Doctor's commands share the Ask dialog's flat face: the height their
//! place calls for, the fill, border and ink of their emphasis, and the
//! shared hover and pressed fills. A click leaves the keyboard where it
//! was, as the Doctor's buttons always have, and a risky fix keeps the
//! face of its hold.

use rune::Color;

use super::*;
use crate::ui::scale::{CONTROL_REGULAR, CONTROL_SMALL};

const SIZE: (f32, f32) = (1280., 800.);
const NARROW: (f32, f32) = (980., 640.);

/// The Doctor's commands, by their keys or the start of them.
const COMMANDS: &[&str] = &[
    CHECK,
    "doctor-offer-",
    "doctor-apply-",
    "doctor-cancel-",
    fix::BACK_KEY,
    "doctor-talk-setup",
    "doctor-talk-start",
    "doctor-talk-decline",
    "doctor-talk-restart",
    "doctor-talk-use-key",
];

fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let (_, show) = crate::SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"));
    rt.update(|s, _| {
        // Nothing a press here could start passes the gate.
        s.windows.first_mut().gate.look_only();
        show(s);
    });
    settle(&mut rt, 4);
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

fn fill_of(rt: &Runtime<App>, key: &str) -> Option<Color> {
    command(rt, key).0.effective_fill
}

#[test]
fn doctor_commands_draw_the_flat_face_where_they_stand() {
    let found = scene("doctor-found", SIZE);
    let check = assert_face(&found, CHECK, plain(&found, CONTROL_REGULAR));
    assert_eq!(check.label.as_deref(), Some(rules::CHECK_AGAIN));
    let offer = key_of(&found, "doctor-offer-");
    assert_face(&found, &offer, primary(&found, CONTROL_REGULAR));

    let steps = scene("doctor-fix-steps", SIZE);
    let apply = assert_face(
        &steps,
        &fix::apply_key(scenes::SAFE),
        primary(&steps, CONTROL_REGULAR),
    );
    assert_eq!(apply.label.as_deref(), Some("Apply the fix"));
    assert_face(
        &steps,
        &fix::cancel_key(scenes::SAFE),
        plain(&steps, CONTROL_REGULAR),
    );

    // A risky fix applies only after a hold, and keeps the danger outline
    // that says so.
    let risky = scene("doctor-fix-steps-risky", SIZE);
    let p = &risky.state.palette;
    let hold = Face {
        height: CONTROL_REGULAR,
        fill: p.sheet,
        border: Some(p.danger.alpha(0.6)),
        ink: p.danger,
    };
    assert_face(&risky, &fix::apply_key(scenes::RISKY), hold);

    // Beside a row, a command takes the compact height.
    let waiting = scene("doctor-fix-waiting", SIZE);
    let cancel = key_of(&waiting, "doctor-cancel-");
    assert_face(&waiting, &cancel, plain(&waiting, CONTROL_SMALL));
    let back = scene("doctor-fix-back", SIZE);
    assert_face(&back, fix::BACK_KEY, primary(&back, CONTROL_SMALL));

    let setup = scene("doctor-talk-setup", SIZE);
    assert_face(
        &setup,
        "doctor-talk-setup",
        primary(&setup, CONTROL_REGULAR),
    );
    let consent = scene("doctor-talk-consent", SIZE);
    assert_face(
        &consent,
        "doctor-talk-start",
        primary(&consent, CONTROL_REGULAR),
    );
    assert_face(
        &consent,
        "doctor-talk-decline",
        plain(&consent, CONTROL_REGULAR),
    );
    // Preview stays a link: no border, in the link's ink.
    let (preview, words) = command(&consent, "doctor-talk-preview");
    assert_eq!(preview.border_color, None);
    assert_eq!(words.text_color, Some(consent.state.palette.link_ink));
    let ended = scene("doctor-talk-ended", SIZE);
    assert_face(
        &ended,
        "doctor-talk-restart",
        plain(&ended, CONTROL_REGULAR),
    );

    // Use key waits beside its field, dimmed, saying why it waits.
    let signin = scene("doctor-talk-signin", SIZE);
    let (use_key, words) = command(&signin, "doctor-talk-use-key");
    assert_face(
        &signin,
        "doctor-talk-use-key",
        plain(&signin, CONTROL_SMALL),
    );
    assert!(use_key.disabled && !use_key.focusable);
    assert!(
        (use_key.opacity - 0.55).abs() < 0.001,
        "{}",
        use_key.opacity
    );
    let drawn = words.text.unwrap_or_default();
    assert!(
        use_key
            .label
            .as_deref()
            .is_some_and(|label| label.starts_with(&format!("{drawn}: "))),
        "{:?}",
        use_key.label
    );
}

#[test]
fn doctor_commands_show_hover_and_press_and_a_click_leaves_the_keyboard() {
    let mut rt = scene("doctor-found", SIZE);
    let offer = key_of(&rt, "doctor-offer-");
    let (sheet_2, sheet_3, hover, pressed) = {
        let p = &rt.state.palette;
        (p.sheet_2, p.sheet_3, p.action_hover, p.action_pressed)
    };
    for (key, hover, pressed) in [
        (CHECK.to_owned(), sheet_2, sheet_3),
        (offer, hover, pressed),
    ] {
        let [x, y, w, h] = command(&rt, &key).0.rect;
        let (x, y) = (x + w / 2., y + h / 2.);
        rt.pointer_move(x, y);
        settle(&mut rt, 2);
        assert_eq!(fill_of(&rt, &key), Some(hover), "{key}: hover");
        rt.pointer_down(x, y);
        // The pressed fill eases in; judge it once it is whole.
        for _ in 0..60 {
            if command(&rt, &key).0.press >= 1. {
                break;
            }
            rt.frame(1. / 60.);
        }
        assert_eq!(fill_of(&rt, &key), Some(pressed), "{key}: pressed");
        assert!(
            !command(&rt, &key).0.focused,
            "{key}: a click took the keyboard"
        );
        // Let go away from it, so the press acts on nothing.
        rt.pointer_move(1., 1.);
        rt.pointer_up(1., 1.);
        settle(&mut rt, 2);
    }
}

#[test]
fn doctor_commands_keep_their_words_inside_at_the_narrowest_window() {
    for name in [
        "doctor-long",
        "doctor-fix-steps",
        "doctor-fix-waiting",
        "doctor-fix-back",
        "doctor-talk-long",
        "doctor-talk-consent",
        "doctor-talk-signin",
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

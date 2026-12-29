use std::collections::HashSet;

use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::{CLOSE_BUTTON, Dialog, ESC_HINT, FOOT, FRAME_RADIUS, HEAD, SURFACE};
use crate::screen_tests::{settle, window_of};
use crate::state::App;

const DOCUMENT_SCENES: &[&str] = &[
    "document-markdown",
    "document-source",
    "document-find",
    "document-find-none",
    "document-find-narrow",
    "document-find-source",
    "document-find-notes",
    "document-find-ask",
    "document-picture",
    "document-picture-300",
    "document-video",
    "document-binary",
    "document-long",
    "document-notes",
    "document-notes-cards",
    "document-notes-kept",
    "document-notes-refused",
    "changes-wide",
    "changes-narrow",
];

fn check_frame(rt: &Runtime<App>, scene: &str) {
    let elements = rt.elements();
    let find = |key| {
        elements
            .iter()
            .find(|el| !el.exiting && el.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{scene}: missing {key}"))
    };
    let surface = find(SURFACE);
    let head = find(HEAD);
    let foot = find(FOOT);
    assert!(
        under(head, surface) && under(foot, surface),
        "{scene}: the frame must own both bars"
    );
    // A dialog opened over another leaves the covered one drawn beneath it,
    // inert, with its own close button. The frame checked here is the open
    // dialog's, so a covered dialog's close doesn't count.
    let covered = |el: &ElementInfo| {
        (0..rt.state.windows.first().covered_dialogs.len()).any(|at| {
            let level = format!("dialog-level-{at}");
            el.path.split('/').any(|part| part == level)
        })
    };
    let closes: Vec<_> = elements
        .iter()
        .filter(|el| !el.exiting && el.key.as_deref() == Some(CLOSE_BUTTON) && !covered(el))
        .collect();
    assert_eq!(
        closes.len(),
        1,
        "{scene}: expected exactly one dialog close button"
    );
    assert!(under(closes[0], head), "{scene}: close is not in the head");
    assert!(
        contains(head.rect, closes[0].rect),
        "{scene}: close overflows the head"
    );

    let hints = find("dialog-hints");
    let displayed_hints: Vec<_> = elements
        .iter()
        .filter(|el| {
            !el.exiting
                && el
                    .parent
                    .is_some_and(|parent| elements[parent].path == hints.path)
        })
        .collect();
    let last = displayed_hints.last().expect("there must be a last hint");
    let mut words = HashSet::new();
    for hint in displayed_hints.iter() {
        let action = elements
            .iter()
            .rev()
            .find(|el| under(el, hint) && el.text.is_some())
            .and_then(|el| el.text.as_deref())
            .expect("each hint names an action after its keys");
        assert!(
            words.insert(action),
            "{scene}: repeated hint words: {action}"
        );
    }
    assert!(under(hints, foot), "{scene}: hints are not in the foot");
    if let Some(count) = elements
        .iter()
        .find(|el| el.key.as_deref() == Some("notes-count"))
    {
        assert!(
            under(count, foot) && !count.text_cut,
            "{scene}: notes count must fit in the foot"
        );
    }
    assert_eq!(
        last.key.as_deref(),
        Some(ESC_HINT),
        "{scene}: Esc must be last"
    );
    assert!(
        elements
            .iter()
            .any(|el| under(el, last) && el.text.as_deref() == Some("Esc")),
        "{scene}: no Esc chip"
    );

    for el in elements
        .iter()
        .filter(|el| !el.exiting && el.role == "button")
    {
        if under(el, head) || under(el, foot) {
            assert!(
                contains(surface.rect, el.rect),
                "{scene}: clipped frame control {}",
                el.path
            );
        }
    }

    assert_eq!(surface.radius, FRAME_RADIUS, "{scene}: surface radius");
    assert!(
        surface.clips,
        "{scene}: the surface must clip content at its rounded edge"
    );
    for el in elements
        .iter()
        .filter(|el| !el.exiting && under(el, surface))
    {
        if el.visible[2] > 0. && el.visible[3] > 0. {
            assert!(
                contains(surface.rect, el.visible),
                "{scene}: {} is visible outside the dialog",
                el.path
            );
        }
    }
}

fn under(child: &ElementInfo, parent: &ElementInfo) -> bool {
    child
        .path
        .strip_prefix(&parent.path)
        .is_some_and(|path| path.starts_with('/'))
}

fn contains([x, y, w, h]: [f32; 4], [left, top, width, height]: [f32; 4]) -> bool {
    let tolerance = 0.5;
    left >= x - tolerance
        && top >= y - tolerance
        && left + width <= x + w + tolerance
        && top + height <= y + h + tolerance
}

fn check_find_head(rt: &Runtime<App>, name: &str) {
    use alfonso_core::panes::document::find::FIELD_MIN_WIDTH;

    let elements = rt.elements();
    let find = |key| {
        elements
            .iter()
            .find(|el| !el.exiting && el.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{name}: missing {key}"))
    };
    let head = find(if name == "document-find-ask" {
        "document-header"
    } else {
        HEAD
    });
    let field = find("document-find-field");
    assert!(
        field.rect[2] >= FIELD_MIN_WIDTH,
        "{name}: field is only {} points",
        field.rect[2]
    );
    assert!(contains(head.rect, field.rect));
    let editor = elements
        .iter()
        .find(|el| under(el, field) && el.key.as_deref() == Some("input"))
        .unwrap();
    let count = find("document-find-count");
    assert!(
        editor.rect[0] + editor.rect[2] <= count.rect[0],
        "{name}: count overlaps the editor"
    );
    let mut end = field.rect[0] + field.rect[2];
    for key in [
        "document-find-previous",
        "document-find-next",
        "document-find-close",
    ] {
        let button = find(key);
        assert!(contains(head.rect, button.rect), "{name}: clipped {key}");
        assert!(
            end <= button.rect[0],
            "{name}: {key} overlaps another control"
        );
        end = button.rect[0] + button.rect[2];
    }
}

/// The scenes of every other framed dialog but the doctor's.
const OTHER_SCENES: &[&str] = &[
    "model-dialog",
    "wdlg-context-tools",
    "stop-all-dialog",
    "pg-rename",
    "artifact-review-reason",
    "room-new-filled",
    "device-approve-join",
    "chat-command-setting",
    "room-adjourn",
    "call-aft-long",
    "room-dialog-long",
    "conversation-long",
    "call-card-page-long",
    "wdlg-long",
    "run-chart-long",
    "words-long",
];
const WIDE: (f32, f32) = (1400., 1000.);
const SMALL: (f32, f32) = (900., 700.);

fn in_each_scene<'a>(
    scenes: impl IntoIterator<Item = &'a str>,
    size: (f32, f32),
    check: impl Fn(&Runtime<App>, &str),
) {
    for name in scenes {
        check(&open_scene(name, size), name);
    }
}

fn check_document(rt: &Runtime<App>, name: &str) {
    if name != "document-find-ask" {
        check_frame(rt, name);
    }
    if name.starts_with("document-find") {
        check_find_head(rt, name);
    }
}

fn check_other(rt: &Runtime<App>, name: &str) {
    check_frame(rt, name);
    if name == "model-dialog" {
        use alfonso_core::panes::model_dialog::{MOVE_MODEL_HINT, MOVE_OPTION_HINT};
        for words in [MOVE_MODEL_HINT, MOVE_OPTION_HINT] {
            assert!(has_hint(rt, words), "the model picker has room for {words}");
        }
    }
}

fn doctor_scenes() -> impl Iterator<Item = &'static str> {
    use super::doctor::{scenes, talk_scenes};
    scenes::NAMES
        .iter()
        .chain(talk_scenes::NAMES.iter())
        .copied()
}

// Every framed dialog has one close button, in its head, and Esc last in its
// foot, at both sizes.
#[test]
fn a_documents_frame_has_one_close_in_its_head_and_escape_last_in_its_foot() {
    in_each_scene(DOCUMENT_SCENES.iter().copied(), WIDE, check_document);
}

#[test]
fn a_documents_frame_holds_in_a_small_window() {
    in_each_scene(DOCUMENT_SCENES.iter().copied(), SMALL, check_document);
}

#[test]
fn a_doctor_dialogs_frame_has_one_close_in_its_head_and_escape_last_in_its_foot() {
    in_each_scene(doctor_scenes(), WIDE, check_frame);
}

#[test]
fn a_doctor_dialogs_frame_holds_in_a_small_window() {
    in_each_scene(doctor_scenes(), SMALL, check_frame);
}

#[test]
fn every_other_dialogs_frame_has_one_close_in_its_head_and_escape_last_in_its_foot() {
    in_each_scene(OTHER_SCENES.iter().copied(), WIDE, check_other);
}

#[test]
fn every_other_dialogs_frame_holds_in_a_small_window() {
    in_each_scene(OTHER_SCENES.iter().copied(), SMALL, check_other);
}

#[test]
fn a_frame_narrower_than_its_dialog_keeps_its_close_and_escape() {
    let names = [
        "model-long",
        "chat-command-setting",
        "call-aft-long",
        "document-long",
    ];
    in_each_scene(names, (512., 700.), |rt, name| {
        let width = if name == "document-long" { 448. } else { 480. };
        let surface = crate::screen_tests::rect_of(rt, SURFACE).unwrap();
        assert_eq!(surface[2], width);
        check_frame(rt, name);
        if name == "chat-command-setting" {
            assert!(has_hint(rt, alfonso_core::panes::command_sheet::HOLD_HINT));
        }
    });
}

#[test]
fn pointer_selects_document_diff_code_only_in_a_writable_window() {
    let words = "   let width = available.width;";
    for (scene, size) in [
        ("changes-wide", (1400., 1000.)),
        ("changes-narrow", (900., 700.)),
    ] {
        let mut rt = open_scene(scene, size);
        let drag = |rt: &mut Runtime<App>| {
            let node = rt
                .elements()
                .into_iter()
                .find(|node| {
                    node.path.contains("/changes-rows/") && node.text.as_deref() == Some(words)
                })
                .expect("the first line of the document diff");
            let [x, y, w, h] = node.rect;
            let y = y + h / 2.;
            let end = x + w.min(node.text_size.unwrap()[0]) - 0.5;
            rt.pointer_move(x + 0.5, y);
            rt.pointer_down(x + 0.5, y);
            rt.frame(0.);
            rt.pointer_move(end, y);
            rt.frame(0.);
            rt.pointer_up(end, y);
            settle(rt, 2);
        };
        drag(&mut rt);
        assert_eq!(
            rt.selected_text().as_deref(),
            Some(words),
            "{scene}: the diff code did not select"
        );
        rt.update(|s, _| s.windows.first_mut().gate.look_only());
        settle(&mut rt, 2);
        assert!(
            rt.selected_text().is_none(),
            "{scene}: the selection stayed after switching to look-only"
        );
        drag(&mut rt);
        assert!(
            rt.selected_text().is_none(),
            "{scene}: look-only diff code selected"
        );
    }
}

/// The frame fills the action a dialog is for in ink. An action that can't
/// be taken back must not look like that ordinary next step.
#[test]
fn an_action_that_cannot_be_taken_back_keeps_the_danger_colour() {
    let rt = open_scene("room-adjourn", (900., 700.));
    let danger = rt.state.palette.danger;
    let elements = rt.elements();
    let confirm = elements
        .iter()
        .find(|el| !el.exiting && el.key.as_deref() == Some(super::CONFIRM))
        .expect("the question's confirming button");
    assert_eq!(confirm.fill, danger, "Adjourn is not filled in danger");

    let rt = open_scene("stop-all-dialog", (900., 700.));
    let elements = rt.elements();
    let hold = elements
        .iter()
        .find(|el| !el.exiting && el.key.as_deref() == Some(super::stop_everything::BUTTON))
        .expect("the hold button");
    assert!(
        elements
            .iter()
            .any(|el| under(el, hold) && el.text.is_some() && el.text_color == Some(danger)),
        "the hold button's words are not in danger"
    );
    assert_ne!(
        hold.fill, rt.state.palette.ink,
        "the hold button is filled in ink"
    );
}

fn has_hint(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().any(|el| {
        !el.exiting
            && el.path.contains("/dialog-foot/dialog-hints/")
            && el.text.as_deref() == Some(words)
    })
}

#[test]
fn every_key_advertised_in_the_documents_plain_foot_acts() {
    let size = (1400., 1000.);
    let source = || {
        let mut rt = open_scene("document-source", size);
        rt.update(|s, tx| {
            s.windows.get_mut(tx.window_key()).gate.look_only();
            tx.focus(SURFACE, false);
        });
        settle(&mut rt, 2);
        rt
    };
    let rt = source();
    let elements = rt.elements();
    let mut keys = Vec::new();
    for hint in elements.iter().filter(|el| {
        el.parent
            .is_some_and(|parent| elements[parent].key.as_deref() == Some("dialog-hints"))
    }) {
        let text = elements
            .iter()
            .filter(|el| under(el, hint))
            .filter_map(|el| el.text.as_deref());
        let mut text = text.peekable();
        while let Some(key) = text.next() {
            if text.peek().is_some() {
                keys.push(key);
            }
        }
    }
    assert!(keys.contains(&"Esc"));
    assert!(
        keys.contains(
            &alfonso_core::panes::document::FileCommand::OpenIn
                .shortcut()
                .unwrap()
        )
    );
    for chip in keys {
        let mut rt = source();
        let mut mods = Mods::default();
        let key = match chip {
            "Esc" => Key::Escape,
            "⌘+" | "Ctrl++" => {
                mods.cmd = true;
                Key::Text("+".into())
            }
            "⌘−" | "Ctrl+−" => {
                mods.cmd = true;
                Key::Text("-".into())
            }
            "⌘0" | "Ctrl+0" => {
                mods.cmd = true;
                Key::Text("0".into())
            }
            "⇧⌘O" | "Ctrl+Shift+O" => {
                mods.cmd = true;
                mods.shift = true;
                Key::Command('o')
            }
            "⌘F" | "Ctrl+F" => {
                mods.cmd = true;
                Key::Command('f')
            }
            // macOS delivers a Command chord as `Key::Command` with its
            // character, which is what the history keys match there.
            "⌘[" | "⌘]" => {
                mods.cmd = true;
                Key::Command(chip.chars().last().unwrap())
            }
            "Alt+←" | "Alt+→" => {
                mods.alt = true;
                if chip.ends_with('←') {
                    Key::Left
                } else {
                    Key::Right
                }
            }
            _ => Key::Text(chip.into()),
        };
        let event = KeyEvent { key, mods };
        if chip == "Esc" {
            rt.key(event);
            rt.frame(0.);
            assert!(
                rt.state.windows.first().dialog.is_none(),
                "Esc did not close the source reader"
            );
        } else {
            rt.update(|s, tx| {
                assert!(
                    super::before_key(s, &event, tx) || super::key(s, &event, tx),
                    "the displayed {chip} shortcut does nothing in a source reader",
                );
            });
        }
    }
}

// A reading's head and foot have no control along their top edge, halfway
// across. A press there must stay with the reading and never reach the
// backdrop beneath it, which closes the reading. The document reader and the
// ask take such a press on their own panel; the others need the floor
// `press_floor` lays under the panel.
#[test]
fn a_press_on_the_bare_head_or_foot_of_a_reading_leaves_it_open() {
    use crate::screen_tests::{click, rect_of};
    for name in [
        "document-markdown",
        "document-find-ask",
        "room-dialog-long",
        "conversation-long",
        "call-card-page-long",
        "words-long",
        "wdlg-long",
        "run-chart-long",
    ] {
        let mut rt = open_scene(name, (1400., 1000.));
        let shown = rt
            .state
            .windows
            .first()
            .dialog
            .as_ref()
            .and_then(Dialog::reading);
        assert!(shown.is_some(), "{name}: the dialog is not a reading");
        for (bar, key) in [("head", HEAD), ("foot", FOOT)] {
            let [x, y, w, _] = rect_of(&rt, key).unwrap_or_else(|| panic!("{name}: no {bar}"));
            click(&mut rt, [x + w / 2., y + 3., 0., 0.]);
            settle(&mut rt, 2);
            assert_eq!(
                rt.state
                    .windows
                    .first()
                    .dialog
                    .as_ref()
                    .and_then(Dialog::reading),
                shown,
                "{name}: a press on the bare {bar} closed the reading"
            );
        }
    }
}

fn open_scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let (_, scene) = crate::SCENES.iter().find(|(key, _)| *key == name).unwrap();
    rt.update(|s, _| scene(s));
    settle(&mut rt, 3);
    assert!(
        (DOCUMENT_SCENES.contains(&name)
            && name != "document-find-ask"
            && matches!(
                rt.state.windows.first().dialog.as_ref(),
                Some(Dialog::Document(_))
            ))
            || ((super::doctor::scenes::NAMES.contains(&name)
                || super::doctor::talk_scenes::NAMES.contains(&name))
                && matches!(
                    rt.state.windows.first().dialog.as_ref(),
                    Some(Dialog::Doctor(_))
                ))
            || matches!(
                (name, rt.state.windows.first().dialog.as_ref()),
                ("document-find-ask", Some(Dialog::Ask(_)))
                    | ("model-dialog" | "model-long", Some(Dialog::Model(_)))
                    | ("wdlg-context-tools", Some(Dialog::ContextPart(_)))
                    | ("stop-all-dialog", Some(Dialog::StopEverything(_)))
                    | ("pg-rename", Some(Dialog::RenamePage(_)))
                    | ("artifact-review-reason", Some(Dialog::Note(_)))
                    | ("room-new-filled", Some(Dialog::NewRoom(_)))
                    | ("device-approve-join", Some(Dialog::DeviceApproval(_)))
                    | ("chat-command-setting", Some(Dialog::CommandSheet(_)))
                    | ("room-adjourn", Some(Dialog::Confirm(_)))
                    | ("call-aft-long", Some(Dialog::Call(_)))
                    | ("room-dialog-long", Some(Dialog::Room(_)))
                    | ("conversation-long", Some(Dialog::Conversation(_)))
                    | ("call-card-page-long", Some(Dialog::CallWords(_)))
                    | ("wdlg-long", Some(Dialog::Work(_)))
                    | ("run-chart-long", Some(Dialog::RunChart(_)))
                    | ("words-long", Some(Dialog::Words(_)))
            ),
        "{name}: scene did not open its expected dialog"
    );
    rt
}

//! The form's fields, moving the dialog to another window, and every page at
//! the sizes it must fit, by the keyboard alone.

use alfonso_core::panes::catalog::add_server::stdio::advanced;

use super::*;
use crate::dialog::one_holder;

#[test]
fn what_is_typed_reaches_the_entry_byte_for_byte() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = on_form(by);
        type_into(&mut rt, keys::PROGRAM_NAME, "Notes index");
        type_into(&mut rt, keys::PROGRAM, "npx -y notes");
        assert!(!shows(&rt, form::PROGRAM_RULE), "{by:?}: not while typed");
        leave_field(&mut rt);
        assert!(shows(&rt, form::PROGRAM_RULE), "{by:?}: never split");
        assert!(!program(&rt).may_review());
        retype(
            &mut rt,
            keys::PROGRAM,
            "notes index".replace(' ', "-").as_str(),
        );
        assert!(!shows(&rt, form::PROGRAM_RULE), "{by:?}");
        let typed = ["--local", " two words ", ""];
        for argument in typed {
            by.press(&mut rt, keys::ADD_ARGUMENT);
            let field = focused(&rt).expect("the new field takes the keyboard");
            assert!(field.starts_with("add-server-argument-"), "{by:?}: {field}");
            if !argument.is_empty() {
                type_into(&mut rt, &field, argument);
            }
        }
        assert_eq!(program(&rt).form.args(), typed);
        let checked = program(&rt).form.check().expect("nothing stops it");
        assert_eq!(checked.entry.value()["args"], json!(typed));
        assert_eq!(checked.entry.value()["access"], "folders_internet");
        only_read(&rt);
    }
}

#[test]
fn removing_an_argument_moves_the_keyboard_to_the_next_or_to_add() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = on_form(by);
        let mut fields = Vec::new();
        for argument in ["one", "two", "three"] {
            press(&mut rt, keys::ADD_ARGUMENT);
            let field = focused(&rt).unwrap();
            type_into(&mut rt, &field, argument);
            fields.push(field);
        }
        let remove = |rt: &Runtime<App>, label: &str| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.label.as_deref() == Some(label))
                .and_then(|e| e.key)
                .unwrap_or_else(|| panic!("{label} is drawn"))
        };
        let second = remove(&rt, "Remove argument 2");
        by.press(&mut rt, &second);
        assert_eq!(program(&rt).form.args(), ["one", "three"]);
        assert_eq!(focused(&rt).as_ref(), Some(&fields[2]), "{by:?}: the next");
        let last = remove(&rt, "Remove argument 2");
        by.press(&mut rt, &last);
        assert_eq!(focused(&rt).as_deref(), Some(keys::ADD_ARGUMENT), "{by:?}");
        let only = remove(&rt, "Remove argument 1");
        by.press(&mut rt, &only);
        assert!(program(&rt).form.args().is_empty());
        assert_eq!(focused(&rt).as_deref(), Some(keys::ADD_ARGUMENT), "{by:?}");
    }
}

#[test]
fn the_working_folder_is_typed_or_picked() {
    let mut rt = filled();
    assert!(!shows(&rt, choices::TEMPORARY_FOLDER), "none is typed");
    type_into(&mut rt, keys::WORKING_FOLDER, "~/Notes");
    assert!(shows(&rt, choices::TEMPORARY_FOLDER), "it isn't used yet");
    leave_field(&mut rt);
    assert!(shows(&rt, form::FOLDER_RULE));
    press(&mut rt, keys::CHOOSE_FOLDER);
    let (kind, _) = rt.file_dialog().expect("the folder picker opens");
    assert_eq!(kind, FileDialogKind::Folder);
    rt.resolve_file_dialog(Some(NOTES.into())).unwrap();
    wait(&mut rt, "the picked folder", |rt| {
        program(rt).form.working_folder() == NOTES
    });
    assert!(!shows(&rt, form::FOLDER_RULE));
    assert!(!unseen(&rt, NOTES), "the field shows it");
    // An answer that comes after the page it was asked from has gone changes
    // nothing.
    press(&mut rt, keys::CHOOSE_FOLDER);
    press(&mut rt, keys::CHANGE_SANDBOX);
    rt.resolve_file_dialog(Some("/home/ada/Late".into()))
        .unwrap();
    settle(&mut rt);
    assert_eq!(program(&rt).form.working_folder(), NOTES);
}

/// Continue opens the review with everything as typed, and Back leads to the
/// form again. Nothing is sent by either.
#[test]
fn review_shows_the_form_and_back_returns_to_it() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = filled();
        press(&mut rt, keys::ADD_ARGUMENT);
        let argument = focused(&rt).unwrap();
        type_into(&mut rt, &argument, "a folder");
        by.press(&mut rt, keys::CONTINUE);
        wait(&mut rt, "the review shows", |rt| {
            shown(rt) == Some(Stdio::Review)
        });
        assert!(
            shows(&rt, "notes-index \u{201c}a folder\u{201d}"),
            "{by:?}: one argument, whose space is its own"
        );
        by.press(&mut rt, keys::BACK);
        wait(&mut rt, "the form shows", |rt| {
            shown(rt) == Some(Stdio::Form) && focused(rt).as_deref() == Some(keys::CONTINUE)
        });
        assert_eq!(program(&rt).form.args(), ["a folder"], "{by:?}");
        only_read(&rt);
    }
}

#[test]
fn a_second_window_takes_the_dialog_with_no_secret_and_nothing_pasted() {
    let mut rt = filled();
    press(&mut rt, keys::ADD_VARIABLE);
    let id = program(&rt).fields[0].id;
    type_into(&mut rt, &keys::variable_name(id), "TOKEN");
    paste_into(&mut rt, &keys::variable_value(id, true), SENTINEL);
    press(&mut rt, keys::ADD_ARGUMENT);
    let argument = focused(&rt).unwrap();
    type_into(&mut rt, &argument, "--local");
    paste_into(
        &mut rt,
        keys::PASTE,
        r#"{"mcpServers": {"Other": {"command": "other"}, "One more": {"command": "more"}}}"#,
    );
    assert!(rect_of(&rt, &keys::entry(1)).is_some());
    rt.update(|s, _| {
        s.open_test_window("b");
        let now = crate::gate::now(s);
        *s.windows.get_mut(Some("b")).gate = Gate::settled(now);
    });
    let old = opened(&rt).map(|opened| opened.core.opening());
    let before = counts(&rt);
    // Brought forward, it stays where it is.
    one_holder::answer_raises(Activation::Activated);
    rt.set_window_key(Some("b"));
    rt.update(super::super::super::open);
    rt.set_window_key(None);
    assert_eq!(opened(&rt).map(|opened| opened.core.opening()), old);
    // Otherwise it moves, as a new opening on the form.
    one_holder::answer_raises(Activation::Denied);
    rt.set_window_key(Some("b"));
    rt.update(super::super::super::open);
    rt.set_window_key(None);
    assert!(opened(&rt).is_none(), "one window at most shows it");
    settle(&mut rt);
    let moved = super::super::super::opened(&rt.state, Some("b")).expect("it moved");
    assert_ne!(Some(moved.core.opening()), old);
    assert_eq!(moved.stdio.page(), Some(Stdio::Form));
    assert_eq!(moved.stdio.form.name(), "Notes index");
    assert_eq!(moved.stdio.form.args(), ["--local"]);
    assert!(moved.import.is_empty());
    assert_eq!(moved.stdio.fields[0].name.text, "TOKEN");
    assert!(moved.stdio.fields[0].secret);
    assert!(
        moved.stdio.fields[0].value.text.is_empty(),
        "no secret moved"
    );
    assert_eq!(counts(&rt), before.map(|count| count + 1), "all read again");
}

/// Whether the element at `at` lies in the element at `of`.
pub(super) fn within(all: &[ElementInfo], mut at: usize, of: usize) -> bool {
    while let Some(parent) = all[at].parent {
        if parent == of {
            return true;
        }
        at = parent;
    }
    false
}

/// The sizes every picture must fit at. The app draws its words at one size,
/// so a computer set to larger words gives it fewer points to draw in; the
/// last size stands for that.
pub(super) const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (560., 420.)];

/// The window sizes a page is drawn at. In the last the dialog is 320 points
/// wide.
const PAGE_SIZES: [(f32, f32); 4] = [SIZES[0], SIZES[1], SIZES[2], (352., 640.)];

#[test]
fn every_page_of_a_server_at_an_address_fits_and_the_keyboard_reaches_every_control() {
    every_dialog_fits(super::super::super::scenes::HTTP, &PAGE_SIZES);
}

/// The pages of a program in `part` of three, so that a run shares them among
/// its processors.
fn every_page_of_a_program_fits(part: usize) {
    let scenes = super::super::super::stdio::scenes::SCENES;
    let parts: Vec<_> = scenes.chunks(scenes.len().div_ceil(3)).collect();
    assert_eq!(parts.len(), 3, "a test for each part");
    every_dialog_fits(parts[part], &PAGE_SIZES);
}

#[test]
fn every_page_of_a_program_fits_and_the_keyboard_reaches_every_control_1() {
    every_page_of_a_program_fits(0);
}

#[test]
fn every_page_of_a_program_fits_and_the_keyboard_reaches_every_control_2() {
    every_page_of_a_program_fits(1);
}

#[test]
fn every_page_of_a_program_fits_and_the_keyboard_reaches_every_control_3() {
    every_page_of_a_program_fits(2);
}

/// Every page and state `scenes` show in the dialog: inside the window,
/// nothing wider than the dialog, every control named, and each reached by
/// Tab in sight. Tab is walked in the lowest window, where the page scrolls
/// most, and in any other whose controls aren't the same in the same order.
pub(super) fn every_dialog_fits(scenes: &[crate::Scene], sizes: &[(f32, f32)]) {
    let mut sizes = sizes.to_vec();
    sizes.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (name, scene) in scenes {
        let mut walked: Vec<Vec<String>> = Vec::new();
        for &size in &sizes {
            let mut rt = window_of(size);
            rt.update(|s, _| scene(s));
            settle(&mut rt);
            let all = rt.elements();
            let surface = all
                .iter()
                .position(|e| !e.exiting && e.key.as_deref() == Some(crate::dialog::SURFACE))
                .unwrap_or_else(|| panic!("{name}: a dialog is drawn"));
            let [x, y, w, h] = all[surface].rect;
            assert!(
                x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
                "{name} at {size:?}: the dialog leaves the window: {:?}",
                all[surface].rect
            );
            let mut controls = Vec::new();
            for (at, e) in all.iter().enumerate() {
                if e.exiting || !within(&all, at, surface) {
                    continue;
                }
                let [left, _, wide, _] = e.rect;
                assert!(
                    left >= x - 0.5 && left + wide <= x + w + 0.5,
                    "{name} at {size:?}: wider than the dialog: {:?} {:?} {:?}",
                    e.key,
                    e.text,
                    e.rect
                );
                if e.focusable {
                    // Rune leaves the name of a protected field out of what
                    // a test may read, as it does its text.
                    let protected = e.key.as_deref().is_some_and(|key| {
                        key.starts_with("add-server-variable-secret-value-") || key == keys::KEY
                    });
                    assert!(
                        protected || e.label.as_ref().is_some_and(|label| !label.is_empty()),
                        "{name}: a control with no spoken name: {:?}",
                        e.key
                    );
                    controls.extend(e.key.clone());
                }
            }
            if walked.contains(&controls) {
                continue;
            }
            let mut left: std::collections::BTreeSet<String> = controls.iter().cloned().collect();
            for _ in 0..controls.len() + 4 {
                key(&mut rt, Key::Tab);
                settle(&mut rt);
                let Some(e) = rt.elements().into_iter().find(|e| !e.exiting && e.focused) else {
                    continue;
                };
                let [_, _, wide, high] = e.visible;
                assert!(
                    wide > 0. && high > 0.,
                    "{name} at {size:?}: {:?} takes the keyboard out of sight",
                    e.key
                );
                if let Some(key) = &e.key {
                    left.remove(key);
                }
            }
            assert!(
                left.is_empty(),
                "{name} at {size:?}: Tab never reaches {left:?}"
            );
            walked.push(controls);
        }
    }
}

/// The words of the first page are never cut short, however narrow it is.
#[test]
fn nothing_on_the_page_is_cut_off_at_320_points() {
    for name in [
        "add-server-stdio",
        "add-server-stdio-filled",
        "add-server-stdio-advanced",
        "add-server-stdio-errors",
        "add-server-stdio-unread",
        "add-server-paste-several",
        "add-server-http",
        "add-server-key",
    ] {
        let mut rt = crate::screen_tests::buttons::scene(name, (352., 640.));
        settle(&mut rt);
        let all = rt.elements();
        let surface = all
            .iter()
            .position(|e| !e.exiting && e.key.as_deref() == Some(crate::dialog::SURFACE))
            .unwrap();
        for (at, e) in all.iter().enumerate() {
            if !e.exiting && within(&all, at, surface) && e.text.is_some() {
                assert!(!e.text_cut, "{name}: {:?} is cut short", e.text);
            }
        }
        // The head and the foot stay whole around what scrolls.
        for key in [crate::dialog::HEAD, crate::dialog::FOOT, keys::CONTINUE] {
            let part = element(&rt, key).unwrap_or_else(|| panic!("{name}: {key}"));
            assert_eq!(part.visible, part.rect, "{name}: {key}");
        }
    }
}

/// Continue says what is wrong with every field, opens Advanced for a wrong
/// limit and puts the keyboard on the first one.
#[test]
fn continue_names_every_field_that_stops_it() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = on_form(by);
        by.press(&mut rt, keys::ADVANCED);
        let idle = keys::limit(advanced::Field::Idle);
        retype(&mut rt, idle, "0");
        leave_field(&mut rt);
        let rule = "Enter a whole number of minutes, 1 or more.";
        assert!(shows(&rt, rule), "{by:?}: the field was left");
        by.press(&mut rt, keys::ADVANCED);
        assert!(element(&rt, idle).is_none(), "{by:?}: closed again");
        assert!(!shows(&rt, form::NAME_RULE), "{by:?}: nothing said yet");
        assert!(enabled(&rt, keys::CONTINUE), "{by:?}: it can be pressed");
        by.press(&mut rt, keys::CONTINUE);
        settle(&mut rt);
        assert_eq!(shown(&rt), Some(Stdio::Form), "{by:?}");
        for said in [form::NAME_RULE, form::PROGRAM_RULE, rule] {
            assert!(shows(&rt, said), "{by:?}: {said}");
        }
        assert_eq!(focused(&rt).as_deref(), Some(keys::PROGRAM_NAME));
        type_into(&mut rt, keys::PROGRAM_NAME, "Notes index");
        type_into(&mut rt, keys::PROGRAM, "notes-index");
        by.press(&mut rt, keys::CONTINUE);
        settle(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some(idle), "{by:?}");
        only_read(&rt);
    }
}

/// Only a limit the person changed is on the review and in the entry that is
/// saved.
#[test]
fn a_changed_limit_is_reviewed_and_saved() {
    let mut rt = filled();
    press(&mut rt, keys::ADVANCED);
    let deadline = keys::limit(advanced::Field::Deadline);
    assert!(!unseen(&rt, "120"), "the default shows");
    retype(&mut rt, deadline, "300");
    press(&mut rt, keys::REMEMBER);
    to_review(&mut rt, By::Pointer);
    assert!(shows(&rt, "300 seconds") && shows(&rt, "Off"));
    assert!(!shows(&rt, "5 minutes") && !shows(&rt, "4 MB"));
    press(&mut rt, keys::SAVE_PROGRAM);
    assert_eq!(
        planned_edit(&rt).1,
        json!({
            "access": "folders_internet",
            "cache_tools_list": false,
            "command": "notes-index",
            "deadline_ms": 300_000,
        })
    );
    let plan = exact_plan(&rt);
    answer_plan(&mut rt, plan);
    assert_eq!(
        sent_so_far(&rt),
        writes(0, 1, 1, 0),
        "the plan is exactly it"
    );
}

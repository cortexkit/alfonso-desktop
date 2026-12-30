//! The Computers pane uses compact commands in rows and full-size buttons
//! in forms. A hold and a choice of sign-in method keep their own controls.

use crate::screen_tests::buttons::{
    COMPACT, FEEDBACK_FRAMES, FORM, assert_flat, command, find, scene, words_of,
};
use crate::screen_tests::settle;
use crate::state::App;
use crate::ui::action::Weight;
use crate::ui::scale::RADIUS_CONTROL;
use rune::Runtime;

/// Checks that the control named `id` is a hold, which keeps its own face.
fn assert_hold(rt: &mut Runtime<App>, id: &str) {
    let hold = command(rt, id);
    assert_ne!(hold.rect[3], FORM, "{id}: a hold took a command's height");
    assert_ne!(
        hold.rect[3], COMPACT,
        "{id}: a hold took a command's height"
    );
}

#[test]
fn computers_rows_and_their_details_use_compact_commands() {
    let mut rt = scene("computers-opened", (1280., 800.));
    for row in [
        "-subc-hub",
        "-ckcred-vault",
        "-ento-hub_move",
        "-Phone",
        "-Desktop app",
    ] {
        let switch = rt
            .elements()
            .into_iter()
            .find(|el| {
                !el.exiting
                    && el.role == "switch"
                    && el.key.as_deref().is_some_and(|key| key.ends_with(row))
            })
            .unwrap_or_else(|| panic!("missing switch {row}"));
        assert_eq!(switch.rect[3], 20.);
    }
    for command in ["Add a phone or app to Test VM", "Unpair Test VM"] {
        assert_flat(&mut rt, command, Weight::Plain, COMPACT);
    }
    // The account area's main command answers at the form height.
    assert_flat(&mut rt, "Join your account", Weight::Primary, FORM);
    let mut rt = scene("computers-paired-row-hold", (1280., 800.));
    assert_hold(&mut rt, "-Desktop app");
}

#[test]
fn an_armed_unpair_stays_filled_and_takes_a_click_s_focus() {
    let mut rt = scene("computers-unpair-armed", (1280., 800.));
    let armed = command(&mut rt, "Press again to unpair");
    assert_eq!(armed.rect[3], COMPACT);
    assert_eq!(
        armed.fill, rt.state.palette.ink,
        "armed unpair keeps its fill"
    );
    // The pane's commands are focused by a click, as its keys expect.
    let elements = rt.elements();
    let add = &elements[find(&elements, "Add a phone or app to Office Mac").unwrap()];
    assert!(add.focusable && !add.focused);
    let [x, y, w, h] = add.rect;
    rt.pointer_down(x + w / 2., y + h / 2.);
    settle(&mut rt, 2);
    assert!(command(&mut rt, "Add a phone or app to Office Mac").focused);
    rt.pointer_move(1., 1.);
    rt.pointer_up(1., 1.);
}

#[test]
fn pairing_and_adding_answers_use_form_commands() {
    let mut rt = scene("computers-pair-code", (1280., 800.));
    assert_flat(&mut rt, "-pairing-match", Weight::Primary, FORM);
    assert_flat(&mut rt, "-pairing-no-match", Weight::Plain, FORM);
    assert_flat(&mut rt, "-pairing-cancel", Weight::Plain, FORM);
    let mut rt = scene("computers-code-armed", (1280., 800.));
    assert_flat(&mut rt, "-add-match", Weight::Primary, FORM);
    assert_flat(&mut rt, "-add-no-match", Weight::Plain, FORM);
    assert_flat(&mut rt, "-add-cancel", Weight::Plain, FORM);
    let mut rt = scene("computers-hub-both", (1280., 800.));
    assert_flat(&mut rt, "-hub-pair", Weight::Primary, FORM);
    let mut rt = scene("computers-all-some", (1280., 800.));
    assert_flat(&mut rt, "-one-step-this-app-check", Weight::Plain, FORM);
    assert_flat(&mut rt, "-one-step-this-app-done", Weight::Primary, FORM);
    assert_hold(&mut rt, "-desktop-leave");
    let mut rt = scene("computers-devices-armed", (1280., 1400.));
    assert_flat(&mut rt, "-Save", Weight::Primary, FORM);
}

#[test]
fn the_sign_in_steps_answer_at_form_height_and_its_ways_stay_choices() {
    let mut rt = scene("delete-code", (1280., 800.));
    assert_flat(&mut rt, "-desktop-copy-code", Weight::Plain, FORM);
    assert_flat(&mut rt, "-desktop-signin-cancel", Weight::Plain, FORM);
    // Copy keeps its mark, drawn before its words.
    let copy = command(&mut rt, "-desktop-copy-code");
    let words = words_of(&rt, "-desktop-copy-code");
    assert!(words.rect[0] > copy.rect[0] + 14., "Copy's mark went");
    let mut rt = scene("delete-confirm", (1280., 800.));
    assert_flat(&mut rt, "-delete-close", Weight::Plain, FORM);
    for way in ["GitHub", "Google", "Email", "Apple", "Passkey"] {
        let choice = command(&mut rt, &format!("-delete-way-{way}"));
        assert_ne!(
            choice.border_color,
            Some(rt.state.palette.action_rule),
            "{way} is a choice, not a command"
        );
    }
}

#[test]
fn deleting_the_account_is_offered_beside_its_row_in_the_danger_ink() {
    let mut rt = scene("delete-row", (1280., 800.));
    assert_flat(
        &mut rt,
        "Delete account\u{2026}",
        Weight::PlainDanger,
        COMPACT,
    );
}

/// The commands each long or narrow scene must show in sight, by the start
/// of their spoken labels, at each window size. In the long scene the add
/// panel's Cancel sits below a 640-point window.
const IN_SIGHT: [(&str, (f32, f32), &[&str]); 6] = [
    ("computers-long", (980., 640.), &["Unpair Office Mac from "]),
    (
        "computers-long",
        (1280., 800.),
        &["Unpair Office Mac from ", "Cancel"],
    ),
    (
        "computers-long",
        (1728., 1080.),
        &["Unpair Office Mac from ", "Cancel"],
    ),
    ("computers-narrow", (980., 640.), NARROW),
    ("computers-narrow", (1280., 800.), NARROW),
    ("computers-narrow", (1728., 1080.), NARROW),
];
const NARROW: &[&str] = &["Add a phone or app to Test VM", "Unpair Test VM"];

#[test]
fn long_names_and_narrow_panes_keep_the_commands_whole_or_said_whole() {
    for (name, size, expected) in IN_SIGHT {
        let rt = scene(name, size);
        let elements = rt.elements();
        let mut seen = Vec::new();
        for (at, e) in elements.iter().enumerate() {
            let [x, _, w, h] = e.rect;
            let [vx, _, vw, vh] = e.visible;
            if e.role != "button"
                || e.exiting
                || e.radius != RADIUS_CONTROL
                || (h != FORM && h != COMPACT)
                || vw <= 0.
                || vh <= 0.
                || !e
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("computers-"))
            {
                continue;
            }
            let label = e.label.clone().unwrap_or_default();
            let words = elements
                .iter()
                .find(|w| w.parent == Some(at) && w.text.is_some())
                .unwrap_or_else(|| panic!("{name} {size:?}: {label:?} draws no words"));
            // Words that give way are still said whole.
            if words.text_cut {
                assert_eq!(
                    Some(&label),
                    words.text.as_ref(),
                    "{name} {size:?}: cut words are not said whole"
                );
            }
            assert!(
                vx == x && vw == w,
                "{name} {size:?}: {label:?} is cut off at its side"
            );
            seen.push(label);
        }
        for want in expected.iter() {
            assert!(
                seen.iter().any(|label| label.starts_with(want)),
                "{name} {size:?}: no {want:?} in sight; saw {seen:?}"
            );
        }
    }
}

#[test]
fn computers_narrow_open_row_keeps_switches_and_commands_inside_the_pane() {
    let rt = scene("computers-paired-row-narrow", (650., 800.));
    let controls: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|el| {
            !el.exiting
                && el.key.as_ref().is_some_and(|key| {
                    key.contains("-share-")
                        || key.contains("-permit-")
                        || key.contains("-add-to-")
                        || key.contains("-unpair-")
                })
        })
        .collect();
    assert_eq!(controls.len(), 5);
    for control in controls {
        assert_eq!(control.visible[2], control.rect[2], "clipped {control:?}");
    }
}

#[test]
fn a_command_shown_only_while_busy_is_dimmed_and_lets_a_click_reach_the_pane() {
    let mut rt = scene("computers-approvals-setting-up", (1280., 800.));
    let busy = command(&mut rt, "Setting up\u{2026}");
    assert_eq!(busy.rect[3], COMPACT);
    assert!(
        busy.disabled && !busy.focusable,
        "a busy command takes no focus"
    );
    assert_eq!(busy.opacity, 0.55, "a disabled plain command is dimmed");
    let [x, y, w, h] = busy.rect;
    let (cx, cy) = (x + w / 2., y + h / 2.);
    rt.pointer_move(cx, cy);
    settle(&mut rt, FEEDBACK_FRAMES);
    assert_eq!(
        command(&mut rt, "Setting up\u{2026}").effective_fill,
        busy.effective_fill
    );
    rt.pointer_down(cx, cy);
    settle(&mut rt, FEEDBACK_FRAMES);
    let held = command(&mut rt, "Setting up\u{2026}");
    assert_eq!(held.effective_fill, busy.effective_fill);
    assert!(held.disabled, "a click enabled a disabled command");
    assert!(!held.focused, "a click focused a disabled command");
    // With no press of its own, the click goes to the pane, which takes the
    // keyboard as a click on its plain content does.
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key);
    assert!(
        focused.is_some_and(|key| key.starts_with("pane-")),
        "the pane does not hold the keyboard after the click"
    );
    rt.pointer_up(cx, cy);
    settle(&mut rt, 2);
}

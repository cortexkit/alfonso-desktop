//! The Safety level page pressed as a person presses it: it reads while in
//! sight, the level cards are one radio group, the folds open from the
//! keyboard, Apply passes the input gate once for exactly the listed
//! changes, and Undo leaves once another setting changes.

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::safety::{self as rules, APPLY_KIND, Read, Request as Call};
use alfonso_core::wire::settings::safety::{SafetyLevel, decode_levels, decode_question};
use alfonso_core::wire::settings::{WatchEvent, decode_watch};

use super::edits::{enter, wait_for};
use super::*;
use crate::source::settings_safety::take_read;

const APPLY: &str = "settings-safety-apply";
const FOLD_NEVER: &str = "settings-safety-fold-never";

/// A linked window drawing the named Safety level scene, with a stand-in
/// for the connection that records what would be sent.
fn safety_window(scene: &str) -> Runtime<App> {
    let mut rt = window();
    let (_, draw) = crate::panes::settings::SAFETY_SCENES
        .iter()
        .find(|(name, _)| *name == scene)
        .expect("a Safety level scene");
    rt.update(|s, _| {
        s.settings_safety.calls = Some(Vec::new());
        linked(s);
        draw(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    rt
}

fn sent(rt: &Runtime<App>) -> Vec<Call> {
    rt.state.settings_safety.calls.clone().unwrap_or_default()
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn picked(rt: &Runtime<App>) -> SafetyLevel {
    rt.state.data.settings_safety.page.picked()
}

#[test]
fn safety_level_page_reads_while_in_sight() {
    let mut rt = window();
    rt.update(|s, _| s.settings_safety.calls = Some(Vec::new()));
    modules(&mut rt);
    assert!(
        sent(&rt).is_empty(),
        "nothing is read before the page shows"
    );
    rt.update(|s, tx| go(s, pane_id(s), Page::Safety, tx));
    wait_for(&mut rt, |rt| has(rt, rules::READING));
    let serial = sent(&rt)
        .iter()
        .find_map(|call| match call {
            Call::Read { serial } => Some(*serial),
            _ => None,
        })
        .expect("the page reads its levels");
    let levels = decode_levels(include_bytes!(
        "../../../fixtures/config-settings-v1/safety-levels-directions.reply.json"
    ))
    .unwrap();
    let question = decode_question(include_bytes!(
        "../../../fixtures/config-settings-v1/safety-question-defaults.reply.json"
    ))
    .unwrap();
    rt.update(|s, _| {
        take_read(
            &mut s.data,
            serial,
            Read::Levels(Box::new(levels)),
            Some(question),
        )
    });
    wait_for(&mut rt, |rt| has(rt, rules::YOUR_LEVEL));
    assert!(has(&rt, "WHAT BALANCED SETS"));
    assert!(
        !shows(&rt, APPLY),
        "a computer at its level has nothing to apply"
    );
}

#[test]
fn safety_level_cards_are_one_radio_group() {
    let mut rt = safety_window("settings-safety-custom");
    assert_eq!(
        picked(&rt),
        SafetyLevel::Balanced,
        "opens on the closest level"
    );
    tab_to(&mut rt, "settings-safety-level-balanced");
    push(&mut rt, Key::Down);
    wait_for(&mut rt, |rt| focused(rt, "settings-safety-level-careful"));
    assert_eq!(
        picked(&rt),
        SafetyLevel::Careful,
        "the arrow picks the next level"
    );
    assert!(has(&rt, "CAREFUL IN SHORT"));
    // Tab leaves the group from the picked card, so a later Tab reaches the
    // folds and the foot's button.
    tab_to(&mut rt, FOLD_NEVER);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| rt.state.data.settings_safety.page.never_open);
    tab_to(&mut rt, APPLY);
}

#[test]
fn safety_level_apply_passes_the_gate_once_for_the_listed_changes() {
    let mut rt = safety_window("settings-safety-custom");
    let operation = rt
        .state
        .data
        .settings_safety
        .page
        .operation()
        .expect("Balanced changes settings here");
    assert_eq!(operation.kind, APPLY_KIND);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    enter(&mut rt, APPLY);
    assert!(
        !sent(&rt)
            .iter()
            .any(|call| matches!(call, Call::Plan { .. })),
        "a press the gate refuses sends nothing"
    );
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let _ = crate::gate::take_authorized();
    enter(&mut rt, APPLY);
    let plans: Vec<Call> = sent(&rt)
        .into_iter()
        .filter(|call| matches!(call, Call::Plan { .. }))
        .collect();
    assert!(
        matches!(
            plans.as_slice(),
            [Call::Plan {
                level: SafetyLevel::Balanced,
                ..
            }]
        ),
        "{plans:?}"
    );
    assert_eq!(crate::gate::take_authorized(), [operation]);
    push(&mut rt, Key::Enter);
    assert_eq!(
        sent(&rt)
            .iter()
            .filter(|call| matches!(call, Call::Plan { .. }))
            .count(),
        1,
        "a second Return while it plans sends nothing more"
    );
}

/// While the Catalog's Save program changes the settings, Apply and Undo are
/// off and say why.
#[test]
fn safety_level_waits_while_a_program_is_saved() {
    for (scene, control) in [
        ("settings-safety-custom", APPLY),
        ("settings-safety-changed", "settings-safety-undo"),
    ] {
        let mut rt = safety_window(scene);
        let off = |rt: &Runtime<App>| {
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.key.as_deref() == Some(control) && e.disabled)
        };
        let before = sent(&rt).len();
        wait_for(&mut rt, |rt| shows(rt, control) && !off(rt));
        rt.update(|s, _| crate::source::settings_safety::program_saves(s, true));
        wait_for(&mut rt, |rt| has(rt, rules::PROGRAM_SAVING));
        assert!(off(&rt), "{scene}");
        rt.update(|s, tx| {
            crate::source::settings_safety::press_apply(s, APPLY, tx);
            crate::source::settings_safety::press_undo(s, "settings-safety-undo", tx);
        });
        assert_eq!(sent(&rt).len(), before, "{scene}: nothing is sent");
        rt.update(|s, _| crate::source::settings_safety::program_saves(s, false));
        wait_for(&mut rt, |rt| !has(rt, rules::PROGRAM_SAVING) && !off(rt));
    }
}

#[test]
fn safety_level_undo_leaves_once_another_setting_changes() {
    let mut rt = safety_window("settings-safety-changed");
    let undo = rules::undo_button();
    wait_for(&mut rt, |rt| has(rt, &undo));
    // A watch event for a module the level didn't touch is another setting
    // changing: Undo can never take that back too.
    let event = decode_watch(include_bytes!(
        "../../../fixtures/config-settings-v1/watch.change.json"
    ))
    .unwrap()
    .unwrap();
    assert!(matches!(&event, WatchEvent::Change { module_id, .. } if module_id == "sample-reader"));
    rt.update(|s, _| crate::source::settings_waiting::take_watch(&mut s.data, event));
    wait_for(&mut rt, |rt| !has(rt, &undo));
    assert_eq!(rt.state.data.settings_safety.page.undo(), None);
}

/// A screen reader's Apply on the Safety level page has the computer ask
/// the person first.
#[test]
fn a_screen_readers_safety_level_is_confirmed_first() {
    use crate::source::screen_reader::played::{Control, asks_first};
    asks_first(
        &mut || safety_window("settings-safety-custom"),
        &Control {
            key: &|_| APPLY.into(),
            readies: false,
            question: "Change the safety level",
            sent: &|rt| {
                let plans = |call: &&Call| matches!(call, Call::Plan { .. });
                sent(rt).iter().filter(plans).count()
            },
        },
    );
}

//! The Safety level page pressed as a person presses it: it reads while in
//! sight, the level cards are one radio group, the folds open from the
//! keyboard, Apply passes the input gate once for exactly the listed
//! changes, and Undo leaves once another setting changes.

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::safety::{
    self as rules, APPLY_ALL_KIND, APPLY_KIND, Planned, Read, Request as Call,
};
use alfonso_core::wire::settings::safety::{
    SafetyLevel, decode_level_plans, decode_levels, decode_question,
};
use alfonso_core::wire::settings::{WatchEvent, decode_watch};

use super::edits::{enter, wait_for};
use super::*;
use crate::source::settings_safety::take_read;

const APPLY: &str = "settings-safety-apply";
const FOLD_SAME: &str = "settings-safety-fold-same";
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

fn review_window() -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| s.settings_safety.calls = Some(Vec::new()));
    modules(&mut rt);
    rt.update(|s, tx| {
        crate::source::settings_safety::describe(&mut s.data, Some(true));
        go(s, pane_id(s), Page::Safety, tx);
    });
    wait_for(&mut rt, |rt| has(rt, rules::READING));
    let serial = sent(&rt)
        .iter()
        .find_map(|call| match call {
            Call::Read { serial } => Some(*serial),
            _ => None,
        })
        .unwrap();
    let levels = decode_levels(include_bytes!(
        "../../../fixtures/config-settings-v1/safety-levels-directions.reply.json"
    ))
    .unwrap();
    rt.update(|s, _| take_read(&mut s.data, serial, Read::Levels(Box::new(levels)), None));
    wait_for(&mut rt, |rt| has(rt, rules::READING_REVIEW));
    assert!(!shows(&rt, APPLY));
    rt
}

fn review_serial(rt: &Runtime<App>, level: SafetyLevel) -> Option<u64> {
    sent(rt).iter().rev().find_map(|call| match call {
        Call::Review {
            serial,
            level: read,
        } if *read == level => Some(*serial),
        _ => None,
    })
}

fn supply_review(rt: &mut Runtime<App>, level: SafetyLevel, sample: &[u8]) -> String {
    wait_for(rt, |rt| review_serial(rt, level).is_some());
    let serial = review_serial(rt, level).unwrap();
    let pair: serde_json::Value = serde_json::from_slice(sample).unwrap();
    let plans = decode_level_plans(&serde_json::to_vec(&pair["reply"]).unwrap()).unwrap();
    let digest = plans[0].digest.clone();
    rt.update(|s, _| {
        crate::source::settings_safety::take_review(&mut s.data, serial, Planned::Plans(plans))
    });
    digest
}

#[test]
fn safety_level_all_offers_apply_for_matching_defaults_with_the_reviewed_digest() {
    let mut rt = review_window();
    let digest = supply_review(
        &mut rt,
        SafetyLevel::Balanced,
        include_bytes!("../../../fixtures/config-settings-v1/plan-level-all-only-written.json"),
    );
    wait_for(&mut rt, |rt| {
        has(rt, &rules::only_written_down(SafetyLevel::Balanced)) && shows(rt, APPLY)
    });
    assert!(!rt.elements().iter().any(|e| {
        !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.starts_with("WHAT BALANCED CHANGES ON THIS COMPUTER"))
    }));
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let _ = crate::gate::take_authorized();
    enter(&mut rt, APPLY);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].kind, APPLY_ALL_KIND);
    assert_eq!(authorized[0].target, format!("balanced:{digest}"));
    assert!(
        sent(&rt)
            .iter()
            .any(|call| matches!(call, Call::Apply { digest: sent, .. } if sent == &digest))
    );
    assert!(
        !sent(&rt)
            .iter()
            .any(|call| matches!(call, Call::Plan { .. }))
    );
}

#[test]
fn safety_level_all_applies_only_the_good_digest_and_has_no_apply_for_refusals_alone() {
    let mut rt = review_window();
    let supply = |rt: &mut Runtime<App>, plans| {
        rt.update(|s, _| crate::source::settings_safety::pick(s, SafetyLevel::Locked));
        wait_for(rt, |rt| review_serial(rt, SafetyLevel::Locked).is_some());
        let serial = review_serial(rt, SafetyLevel::Locked).unwrap();
        rt.update(|s, _| {
            crate::source::settings_safety::take_review(&mut s.data, serial, Planned::Plans(plans));
        });
        wait_for(rt, |rt| has(rt, rules::STAYS_AS_IT_IS));
        assert!(has(rt, "the module refused this field"));
    };

    let mut plans = crate::panes::settings::scenes::left_out_plans(false);
    let good = plans[0].digest.clone();
    // The refused view can also come first; its position cannot make it writable.
    plans.reverse();
    supply(&mut rt, plans);
    assert!(shows(&rt, APPLY));
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let _ = crate::gate::take_authorized();
    tab_to(&mut rt, FOLD_NEVER);
    assert!(rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.role() == rune::accesskit::Role::Group && node.label() == Some(rules::STAYS_SPOKEN)
    }));
    push(&mut rt, Key::Tab);
    assert!(focused(&rt, APPLY));
    push(&mut rt, Key::Enter);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].kind, APPLY_ALL_KIND);
    assert_eq!(authorized[0].target, format!("locked:{good}"));
    let applies = |rt: &Runtime<App>| {
        sent(rt)
            .into_iter()
            .filter_map(|call| match call {
                Call::Apply { press, digest } => Some((press, digest)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let [(press, digest)] = applies(&rt).try_into().unwrap();
    assert_eq!(digest, good);
    rt.update(|s, _| {
        crate::source::settings_safety::take_applied(
            &mut s.data,
            press,
            &good,
            rules::Answer::Applied(3),
        );
    });
    wait_for(&mut rt, |rt| {
        sent(rt)
            .iter()
            .any(|call| matches!(call, Call::Shows { .. }))
    });
    assert_eq!(applies(&rt), [(press, good)]);
    assert!(
        !sent(&rt)
            .iter()
            .any(|call| matches!(call, Call::Plan { .. }))
    );

    let mut rt = review_window();
    supply(
        &mut rt,
        crate::panes::settings::scenes::left_out_plans(true),
    );
    assert!(has(&rt, "Nothing can be changed to Locked right now."));
    assert!(!shows(&rt, APPLY));
    assert!(applies(&rt).is_empty());
}

#[test]
fn safety_level_all_folds_matching_names_separately_from_seven_changes() {
    let mut rt = review_window();
    rt.update(|s, _| crate::source::settings_safety::pick(s, SafetyLevel::Locked));
    supply_review(
        &mut rt,
        SafetyLevel::Locked,
        include_bytes!("../../../fixtures/config-settings-v1/plan-level-all-stamped.json"),
    );
    wait_for(&mut rt, |rt| {
        has(rt, "WHAT LOCKED CHANGES ON THIS COMPUTER · 7")
    });
    assert!(has(
        &rt,
        "1 setting already matches and is written down, too"
    ));
    assert!(!has(&rt, "Sample sync"));
    enter(&mut rt, FOLD_SAME);
    wait_for(&mut rt, |rt| has(rt, "Sample sync"));
    assert!(has(&rt, "confirm"));
    assert!(!has(&rt, "stays as it is, also after updates"));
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
            crate::source::settings_safety::press_apply(s, APPLY, None, tx);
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

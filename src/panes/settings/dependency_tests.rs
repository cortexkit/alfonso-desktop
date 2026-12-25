//! Window tests for settings that depend on something else: a greyed row,
//! a choice value that can't be picked, a setting shown only while a switch
//! is on, a setting never shown, and the review line for a change that
//! shows another setting.

use alfonso_core::gate::Gate;
use alfonso_core::wire::settings::EditAction;
use serde_json::json;

use super::edits::{action_at, enter, value, wait_for};
use super::*;
use scenes::dependencies::Scene;

fn dependencies(scene: Scene) -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        scenes::dependencies::show(s, scene);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    rt
}

/// How many times the window draws `words`.
fn drawn(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|element| element.text.as_deref() == Some(words) && !element.exiting)
        .count()
}

#[test]
fn settings_a_greyed_row_keeps_its_value_and_has_no_control() {
    let mut rt = dependencies(Scene::Unmet);
    wait_for(&mut rt, |rt| has(rt, words::NEEDS_A_MODULE));
    let pane = pane_id(&rt.state);
    // The group's line is said once, under its heading, not on each row.
    assert_eq!(drawn(&rt, words::NEEDS_A_MODULE), 1);
    let key = fields::row_key(pane, "/archive~1sync/enabled");
    let row = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key.as_str()))
        .expect("the greyed row is drawn");
    assert!(row.focusable, "a screen reader can reach the greyed row");
    // A screen reader hears where its value comes from, then why it can't
    // be changed.
    let said = format!("{}. {}", words::TAG_DEFAULT, words::NEEDS_A_MODULE);
    assert_eq!(row.description.as_deref(), Some(said.as_str()));
    // Its value stays, as words in the faint ink, with no switch.
    assert!(
        rect_of(&rt, &fields::control_key(pane, "/archive~1sync/enabled")).is_none(),
        "a greyed setting has no control"
    );
    let on = rt
        .elements()
        .into_iter()
        .find(|element| element.text.as_deref() == Some("On") && !element.exiting)
        .expect("the greyed row's value is drawn");
    assert_eq!(on.text_color, Some(rt.state.palette.ink_3));
    // A press on the row changes nothing.
    click(&mut rt, row.rect);
    settle(&mut rt, 3);
    assert_eq!(action_at(&rt, "/archive~1sync/enabled"), None);
    // The switch beside it needs nothing and keeps its control.
    assert!(rect_of(&rt, &fields::control_key(pane, "/enabled")).is_some());
}

#[test]
fn settings_a_choice_value_that_needs_a_module_cant_be_picked() {
    let mut rt = dependencies(Scene::Unmet);
    let mode = value(&rt, "/mode");
    wait_for(&mut rt, |rt| rect_of(rt, &mode).is_some());
    // The value already set stays shown as set.
    assert!(has(&rt, "Spoken"));
    let before = drawn(&rt, words::NEEDS_A_MODULE);
    enter(&mut rt, &mode);
    wait_for(&mut rt, |rt| rect_of(rt, "menu-item-1").is_some());
    assert_eq!(
        drawn(&rt, words::NEEDS_A_MODULE),
        before + 1,
        "the value says why under its name"
    );
    let spoken = rect_of(&rt, "menu-item-1").unwrap();
    click(&mut rt, spoken);
    settle(&mut rt, 3);
    assert_eq!(action_at(&rt, "/mode"), None, "Spoken can't be picked");
    // The other value still can be.
    if rect_of(&rt, "menu-item-0").is_none() {
        enter(&mut rt, &mode);
    }
    wait_for(&mut rt, |rt| rect_of(rt, "menu-item-0").is_some());
    let silent = rect_of(&rt, "menu-item-0").unwrap();
    click(&mut rt, silent);
    wait_for(&mut rt, |rt| {
        action_at(rt, "/mode") == Some(EditAction::Set(json!("silent")))
    });
}

#[test]
fn settings_a_setting_shown_while_a_switch_is_on_appears_as_the_switch_turns() {
    let mut rt = dependencies(Scene::Unmet);
    let pane = pane_id(&rt.state);
    let switch = value(&rt, "/enabled");
    wait_for(&mut rt, |rt| rect_of(rt, &switch).is_some());
    let shortcut = fields::row_key(pane, "/shortcut");
    assert!(
        rect_of(&rt, &shortcut).is_none(),
        "hidden while the switch is off"
    );
    // A setting its module never shows is on no page.
    assert!(rect_of(&rt, &fields::row_key(pane, "/extension_flag")).is_none());
    assert!(!has(&rt, "extension_flag"));

    // Turning the switch on, before any approval, shows it with its value.
    enter(&mut rt, &switch);
    wait_for(&mut rt, |rt| rect_of(rt, &shortcut).is_some());
    assert_eq!(
        action_at(&rt, "/enabled"),
        Some(EditAction::Set(json!(true)))
    );
    assert!(has(&rt, "Alt+R"));
    // It applies on another system, so it shows greyed.
    assert!(has(&rt, "Applies on Windows only."));
    assert!(rect_of(&rt, &fields::control_key(pane, "/shortcut")).is_none());

    // Turning it off again hides it again.
    enter(&mut rt, &switch);
    wait_for(&mut rt, |rt| rect_of(rt, &shortcut).is_none());
}

#[test]
fn settings_the_review_says_what_a_change_shows() {
    let mut rt = dependencies(Scene::Review);
    wait_for(&mut rt, |rt| {
        has(rt, "Turning enabled on also shows shortcut.")
    });
}

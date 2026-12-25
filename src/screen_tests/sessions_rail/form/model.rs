//! The dialog the form's model is chosen in: opened, searched, picked in and
//! closed by keys, with the keyboard back on the field and the words typed
//! before still there; what its pick puts into the field and into the
//! request; and that it closes with nothing changed once the form's runner
//! is another.

use super::*;
use crate::dialog::Dialog;
use crate::dialog::model::{CANCEL, SEARCH};

/// The model row of the open dialog that says `words`, by where it is drawn.
#[track_caller]
pub(super) fn row(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    let rows: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("model-choice-"))
        })
        .collect();
    rows.iter()
        .find(|e| {
            e.label
                .as_deref()
                .is_some_and(|said| said.starts_with(&format!("{words}, ")))
        })
        .unwrap_or_else(|| {
            panic!(
                "{words:?} is not a model of {:?}",
                rows.iter().map(|e| e.label.clone()).collect::<Vec<_>>()
            )
        })
        .rect
}

/// The model picked in the open dialog, as it reads.
pub(super) fn picked(rt: &Runtime<App>) -> Option<String> {
    choose_model::picked(&rt.state, FIRST)
}

fn dialog_open(rt: &Runtime<App>) -> bool {
    matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::ChooseModel(_))
    )
}

fn focused_key(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)?
        .key
}

/// The form on Studio with "Hello" typed, whose runner offers two models with
/// efforts, one of them faster at a price.
fn with_efforts() -> Desk {
    let desk = unplaced();
    let efforts = json!(["low", "medium", "high"]);
    desk.a.script.always(
        MODELS,
        json!({"result": {"catalog_version": "41", "runner_module": "broca", "models": [
            {"provider": "example", "model": "example-model", "billing": "subscription",
                "variants": efforts, "default_variant": "medium",
                "service_tiers": ["standard"]},
            {"provider": "example", "model": "example-other", "billing": "subscription",
                "variants": efforts, "default_variant": "medium",
                "service_tiers": ["standard", "fast"]},
        ]}}),
    );
    let mut desk = desk.on_studio().with_recorded_choices();
    desk.types("Hello");
    desk
}

/// Opens the dialog from its field by Return.
#[track_caller]
fn opens(desk: &mut Desk) {
    focus(&mut desk.rig.rt, MODEL);
    press(&mut desk.rig.rt, Key::Enter);
    assert!(dialog_open(&desk.rig.rt), "Return opens the dialog");
    assert_eq!(focused_key(&desk.rig.rt).as_deref(), Some(SEARCH));
}

#[test]
fn a_model_is_found_and_taken_by_keys_and_its_effort_goes_with_the_message() {
    let mut desk = with_efforts();
    assert_eq!(desk.says(MODEL), Some("Model, Example Model".into()));
    opens(&mut desk);
    assert_eq!(picked(&desk.rig.rt).as_deref(), Some("Example Model"));
    press(&mut desk.rig.rt, Key::Text("other".into()));
    assert_eq!(picked(&desk.rig.rt).as_deref(), Some("Example Other"));
    assert_eq!(
        desk.says(MODEL),
        Some("Model, Example Model".into()),
        "a pick isn't the form's yet"
    );
    // No effort is picked until the person picks one.
    focus(&mut desk.rig.rt, "model-effort");
    for _ in 0..3 {
        press(&mut desk.rig.rt, Key::Right);
    }
    desk.clicks(choose_model::USE);
    settle(&mut desk.rig.rt, 2);
    assert!(!dialog_open(&desk.rig.rt));
    assert_eq!(
        desk.says(MODEL),
        Some("Model, Example Other \u{b7} High".into())
    );
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(MODEL));
    assert_eq!(desk.box_words(), "Hello");
    assert!(desk.sent().is_empty(), "a choice sent the message");

    desk.send();
    desk.rig.settle();
    let sent = desk.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0]["model"],
        json!({"provider": "example", "model": "example-other", "variant": "high"})
    );
}

#[test]
fn a_model_taken_with_no_effort_names_none_in_the_request() {
    let mut desk = with_efforts();
    opens(&mut desk);
    press(&mut desk.rig.rt, Key::Down);
    press(&mut desk.rig.rt, Key::Enter);
    assert!(!dialog_open(&desk.rig.rt), "Return takes the pick");
    assert_eq!(desk.says(MODEL), Some("Model, Example Other".into()));
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(MODEL));
    desk.send();
    desk.rig.settle();
    assert_eq!(
        desk.sent()[0]["model"],
        json!({"provider": "example", "model": "example-other"})
    );
}

#[test]
fn escape_empties_the_search_and_then_closes_and_cancel_closes_too() {
    let mut desk = with_efforts();
    let before = desk.form().picks().clone();
    opens(&mut desk);
    press(&mut desk.rig.rt, Key::Text("other".into()));
    press(&mut desk.rig.rt, Key::Escape);
    assert!(dialog_open(&desk.rig.rt), "Escape only emptied the search");
    press(&mut desk.rig.rt, Key::Escape);
    assert!(!dialog_open(&desk.rig.rt));
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(MODEL));

    opens(&mut desk);
    press(&mut desk.rig.rt, Key::Down);
    desk.clicks(CANCEL);
    settle(&mut desk.rig.rt, 2);
    assert!(!dialog_open(&desk.rig.rt));
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(MODEL));
    assert_eq!(desk.form().picks(), &before);
    assert_eq!(desk.box_words(), "Hello");
}

/// The model the form already holds can be taken again: the dialog closes
/// and the form stays as it was.
#[test]
fn taking_the_forms_own_model_only_closes() {
    let mut desk = with_efforts();
    desk.until_sends();
    let review = desk.form().review();
    opens(&mut desk);
    press(&mut desk.rig.rt, Key::Enter);
    assert!(!dialog_open(&desk.rig.rt));
    assert_eq!(desk.form().review(), review, "nothing changed");
}

#[test]
fn another_runner_under_the_dialog_closes_it_and_takes_nothing() {
    let mut desk = with_efforts();
    opens(&mut desk);
    press(&mut desk.rig.rt, Key::Down);
    assert_eq!(picked(&desk.rig.rt).as_deref(), Some("Example Other"));
    let id = desk.id;
    let harness = desk.form().picks().harness;
    desk.rig.rt.update(move |s, _| {
        let other = alfonso_core::panes::hire::HARNESSES
            .iter()
            .position(|one| Some(*one) != harness)
            .unwrap();
        forms::pick_runner(s, id, other);
    });
    desk.rig
        .until("the dialog closed", |rig| !dialog_open(&rig.rt));
    settle(&mut desk.rig.rt, 2);
    assert_ne!(
        desk.form()
            .picks()
            .model
            .as_ref()
            .map(|model| model.model.as_str()),
        Some("example-other"),
        "the pick went into the form"
    );
    assert_eq!(desk.box_words(), "Hello");
}

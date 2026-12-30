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

/// Whether the keyboard is in the element `key` names, or in a part of it: a
/// text field's own input holds the keyboard, not the field around it.
fn keyboard_within(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.focused && !e.exiting && e.path.contains(key))
}

/// The form on Studio with "Hello" typed, whose runner offers two models with
/// efforts, one of them faster at a price.
fn with_efforts() -> Desk {
    with_effort_recommendation("medium")
}

fn with_effort_recommendation(recommended: &str) -> Desk {
    let desk = unplaced();
    let efforts = json!(["low", "medium", "high"]);
    desk.a.script.always(
        MODELS,
        json!({"result": {"catalog_version": "41", "runner_module": "broca", "models": [
            {"provider": "example", "model": "example-model", "billing": "subscription",
                "variants": efforts, "default_variant": recommended,
                "service_tiers": ["standard"]},
            {"provider": "example", "model": "example-other", "billing": "subscription",
                "variants": efforts, "default_variant": recommended,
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
    assert_eq!(
        desk.says(MODEL),
        Some("Model, Example Model · Medium".into())
    );
    opens(&mut desk);
    assert_eq!(picked(&desk.rig.rt).as_deref(), Some("Example Model"));
    press(&mut desk.rig.rt, Key::Text("other".into()));
    assert_eq!(picked(&desk.rig.rt).as_deref(), Some("Example Other"));
    assert_eq!(
        desk.says(MODEL),
        Some("Model, Example Model · Medium".into()),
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
fn recommended_effort_reaches_the_quick_session_field_and_open() {
    let mut desk = with_efforts();
    assert_eq!(
        desk.says(MODEL),
        Some("Model, Example Model · Medium".into())
    );
    opens(&mut desk);
    press(&mut desk.rig.rt, Key::Down);
    press(&mut desk.rig.rt, Key::Enter);
    assert!(!dialog_open(&desk.rig.rt), "Return takes the pick");
    assert_eq!(
        desk.says(MODEL),
        Some("Model, Example Other · Medium".into())
    );
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(MODEL));
    assert!(desk.sent().is_empty());
    desk.send();
    desk.rig.settle();
    assert_eq!(
        desk.sent()[0]["model"],
        json!({"provider": "example", "model": "example-other", "variant": "medium"})
    );
}

#[test]
fn quick_form_names_an_unchosen_effort_in_the_field() {
    let mut desk = with_effort_recommendation("unsupported");
    assert_eq!(
        desk.says(MODEL),
        Some("Model, Example Model, No effort chosen".into())
    );
    opens(&mut desk);
    focus(&mut desk.rig.rt, "model-effort");
    press(&mut desk.rig.rt, Key::Right);
    desk.clicks(choose_model::USE);
    settle(&mut desk.rig.rt, 2);
    assert_eq!(desk.says(MODEL), Some("Model, Example Model · Low".into()));
    assert!(desk.sent().is_empty());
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
    // Another model is picked by now, so it asks.
    crate::dialog::discard::let_go(&mut desk.rig.rt);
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

#[test]
fn empty_model_lists_in_quick_sessions_refresh_and_open_the_right_pages() {
    use alfonso_core::wire::Op;
    let models = json!({"result":{"catalog_version":"41", "runner_module":"broca", "models":[
        {"provider":"example", "model":"example-first", "service_tiers":["standard"]},
        {"provider":"example", "model":"example-second", "service_tiers":["standard"]}
    ]}});
    for (reason, words, page) in [
        (
            "list_pending",
            "Model Runner is still starting. Its models show in a few minutes.",
            None,
        ),
        (
            "no_login_fits",
            "No sign-in or key here works with Model Runner.",
            Some(crate::panes::sign_ins::TITLE),
        ),
        (
            "switched_off",
            "Your model settings leave no model for Model Runner.",
            Some(crate::views::SETTINGS_PLACE),
        ),
    ] {
        let mut rig = connected((1280., 800.));
        rig.rt.update(|s, _| name_computers(s));
        let script = rig.service().script.clone();
        serve(&script);
        script.always(
            "catalog.list",
            crate::source::quick_sessions::recorders::routing_catalog(),
        );
        script.always(MODELS, json!({"result": {
            "catalog_version":"41", "runner_module":"broca", "models":[], "empty":{"reason":reason}
        }}));
        rig.ready_here();
        rig.rt.update(crate::rail::quick_area::start);
        let id = shown(&rig).expect("a form on this computer");
        let mut desk = Desk {
            rig,
            a: Recorder::new(),
            id,
        };
        desk.types("Notes for tomorrow");
        desk.until_says(words);
        script.always(MODELS, models.clone());
        if let Some(page) = page {
            desk.clicks("quick-empty-models-open");
            assert_eq!(
                desk.rig.rt.state.view_of(FIRST).id,
                crate::views::place_key(page)
            );
            if reason == "switched_off" {
                assert_eq!(
                    *crate::panes::settings::shown_page(&desk.rig.rt.state, FIRST),
                    alfonso_core::panes::settings::Page::Module(
                        Op::RoutingSettingsPage.module().into()
                    )
                );
            }
            assert_ne!(
                showing(&desk.rig.rt.state, FIRST),
                Some(Showing::Form(desk.id))
            );
            let id = desk.id;
            desk.rig.rt.update(|s, _| {
                assert_eq!(
                    crate::source::quick_sessions::area::open_new(s, FIRST),
                    Some(id)
                );
            });
        } else {
            assert!(rect_of(&desk.rig.rt, "quick-empty-models-open").is_some());
            desk.rig.rt.frame(9.);
            assert!(drawn_text(&desk.rig.rt, words));
            desk.rig.rt.frame(1.1);
        }
        desk.choose(MODEL, "Example Second");
        assert_eq!(desk.says(MODEL).as_deref(), Some("Model, Example Second"));
        assert_eq!(desk.box_words(), "Notes for tomorrow");
        assert!(
            !desk
                .rig
                .service()
                .received()
                .iter()
                .any(|got| got.op == "session.open")
        );
    }
}

#[test]
fn arriving_quick_form_models_take_the_keyboard_only_from_the_empty_list_button() {
    use crate::rail::quick_form::NO_MODEL_OPEN;

    for (on_button, active) in [(true, true), (false, true), (true, false)] {
        let mut rig = connected((1280., 800.));
        rig.rt.update(|s, _| name_computers(s));
        let script = rig.service().script.clone();
        serve(&script);
        script.always(
            "catalog.list",
            crate::source::quick_sessions::recorders::routing_catalog(),
        );
        script.always(
            MODELS,
            json!({"result": {"catalog_version":"41", "runner_module":"broca",
                "models":[], "empty":{"reason":"no_login_fits"}}}),
        );
        rig.ready_here();
        rig.rt.update(crate::rail::quick_area::start);
        let id = shown(&rig).expect("a form on this computer");
        rig.until("Open Sign-ins & keys", |rig| {
            rect_of(&rig.rt, NO_MODEL_OPEN).is_some()
        });
        let words = words_key(id);
        let field = if on_button { NO_MODEL_OPEN } else { &words };
        focus(&mut rig.rt, field);
        assert!(keyboard_within(&rig.rt, field));

        script.always(MODELS, models_reply(&[("example", "example-model", false)]));
        rig.rt.update(move |s, _| {
            *s.windows.first_mut().window_active = active;
            forms::read_again(s, id);
        });
        rig.until("the Model menu", |rig| rect_of(&rig.rt, MODEL).is_some());

        if !on_button {
            assert!(keyboard_within(&rig.rt, field));
        } else if active {
            assert_eq!(focused_key(&rig.rt).as_deref(), Some(MODEL));
            press(&mut rig.rt, Key::Enter);
            assert!(dialog_open(&rig.rt));
            assert_eq!(focused_key(&rig.rt).as_deref(), Some(SEARCH));
        } else {
            assert_ne!(focused_key(&rig.rt).as_deref(), Some(MODEL));
        }
    }
}

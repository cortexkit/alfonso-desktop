//! The vault's sentence above the key field in the form for a key an
//! automation waits for in Flows' details.

use super::*;
use crate::panes::sign_ins::key_form;
use alfonso_core::sign_ins::words;

const SENTENCE: &str = "Without billing, Google may use what you send to improve its products, except in the EEA, Switzerland and the UK.";

fn catalog(route: &str) -> Value {
    fixture("login-provider-note-v1/login-providers.json")["cases"][route]["body"].clone()
}

fn services(route: &str) -> Value {
    fixture("connect-flow-v1.7/connect-describe.json")["cases"][route]["body"].clone()
}

fn google_asked() -> Value {
    asking(|asked| {
        asked["provider"] = "google".into();
        asked["name"] = "google".into();
    })
}

fn rig_with(reply: &Value, catalog: &Value, services: &Value) -> Rig {
    let mut rig = Rig::waiting(reply);
    rig.answer_home(&home("confirm"));
    rig.answer_catalog(catalog);
    rig.answer_services(services);
    rig.asked();
    rig
}

fn note_el(rig: &Rig) -> Option<ElementInfo> {
    rig.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("flow-key-note"))
}

/// Word for word, wrapped, never cut, under the form's explanation and over
/// the key field's label; Get a key stays beside the field.
fn assert_note_above_field(rig: &Rig) {
    let note = note_el(rig).expect("the provider's note element is drawn");
    assert_eq!(note.text.as_deref(), Some(SENTENCE), "word for word");
    assert!(note.wrap, "wraps");
    assert!(!note.text_cut, "never cut: {note:?}");
    assert!(!note.truncate, "never shortened");
    assert!(!note.focusable, "not a control");

    let explanation = rig
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("flow-key-explanation"))
        .expect("form's explanation above the note");
    assert!(
        explanation.text.as_deref().is_some_and(|text| {
            text.starts_with("The vault asks ")
                && text.ends_with(" whether the key works before it saves it.")
        }),
        "the explanation above the note is the form's own: {:?}",
        explanation.text
    );
    let label = rig
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(words::API_KEY))
        .expect("field label drawn");

    let [_, ey, _, eh] = explanation.rect;
    let [nx, ny, nw, nh] = note.rect;
    let ly = label.rect[1];
    assert!(
        ey + eh <= ny + 0.5,
        "under the form's explanation: {ey}..{} vs {ny}",
        ey + eh
    );
    assert!(
        ny < ly && ny + nh <= ly + 1.,
        "over the field's label: {ny}..{} vs {ly}",
        ny + nh
    );
    assert!(nx > 0. && nw > 100., "note has its own room: {nx}, {nw}");

    let field = rect_of(&rig.rt, draw::FIELD).expect("key field drawn");
    assert!(ny + nh <= field[1] + 1., "note above the key field");
    assert!(
        note.visible[2] > 0. && note.visible[3] >= nh - 1.,
        "whole note in sight"
    );

    let link = key_form::link_key(draw::FIELD);
    if let Some([lx, ly2, _, lh2]) = rect_of(&rig.rt, &link) {
        assert!(
            ((ly2 + lh2 / 2.) - (field[1] + field[3] / 2.)).abs() < 2.,
            "Get a key stays on the field's line"
        );
        assert!(
            field[0] + field[2] <= lx + 0.5,
            "Get a key stays after the field"
        );
    }
}

#[test]
fn provider_note_shows_above_the_automations_key_field_and_never_blocks_saving() {
    for route in ["desktop", "phone"] {
        // Keyed under the provider the overview names (`google`).
        let reply = google_asked();
        let mut rig = rig_with(&reply, &catalog(route), &services(route));
        assert_eq!(rig.buttons().len(), 1, "{route}: Add key… offered");

        // Opened from Add key…, before any key is typed — even before the
        // vault's key session has answered.
        rig.open();
        let started = rig.sent();
        assert_eq!(started.len(), 1, "{route}: one login.start");
        assert_eq!(started[0]["method"], "login.start");
        assert_eq!(started[0]["params"]["provider"], "google");
        assert!(
            rect_of(&rig.rt, draw::FIELD).is_some(),
            "{route}: key field drawn"
        );
        assert_note_above_field(&rig);

        rig.vault_opens();
        assert_note_above_field(&rig);
        // It never blocks saving, nor asks for a confirmation of its own.
        rig.type_text(KEY);
        rig.key(Key::Enter);
        assert_eq!(rig.sent_one(), complete(), "{route}: key sent once");
    }

    // The note does not depend on `key_url` either: without an address the
    // link is left out and the sentence still stands above the field.
    let mut without_url = services("desktop");
    without_url["result"]["providers"]["google"]
        .as_object_mut()
        .unwrap()
        .remove("key_url");
    let mut rig = rig_with(&google_asked(), &catalog("desktop"), &without_url);
    rig.open();
    assert_note_above_field(&rig);
    assert!(
        rect_of(&rig.rt, &key_form::link_key(draw::FIELD)).is_none(),
        "no key_url, so no link"
    );
}

#[test]
fn provider_note_for_an_automations_key_only_for_its_provider_and_switching_takes_it_away() {
    // Two missing keys in one overview: the first for google, the second for openai.
    let reply = asking_for(&[
        |asked| {
            asked["provider"] = "google".into();
            asked["name"] = "google".into();
        },
        |_| {},
    ]);
    let mut rig = rig_with(&reply, &catalog("desktop"), &services("desktop"));
    assert_eq!(rig.buttons().len(), 2, "both buttons offered");

    // First open google's form: its sentence is there.
    rig.open();
    assert_note_above_field(&rig);
    assert!(rig.shows(SENTENCE));

    // Leave it, then open the other provider's form: google's note is gone.
    rig.press(draw::LEAVE);
    assert!(!rig.is_open(), "left the first form");
    assert!(!rig.shows(SENTENCE), "no note after the form closed");
    assert!(note_el(&rig).is_none());
    rig.sent();

    let buttons = rig.buttons();
    let openai_at = buttons
        .iter()
        .position(|(label, enabled)| *enabled && label.contains("OpenAI"))
        .expect("OpenAI's Add key button is offered");
    rig.click(rig.button(openai_at));
    let started = rig.sent();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0]["params"]["provider"], "openai");
    assert!(
        rect_of(&rig.rt, draw::FIELD).is_some(),
        "OpenAI's key field drawn"
    );
    assert!(note_el(&rig).is_none(), "no note element on OpenAI's form");
    assert!(
        !rig.shows(SENTENCE),
        "google's note never carried to OpenAI"
    );
    // The form's own explanation is back in its usual place below the field.
    let [_, fy, _, _] = rect_of(&rig.rt, draw::FIELD).unwrap();
    assert!(
        rig.elements().iter().any(|e| {
            !e.exiting
                && e.rect[1] > fy
                && e.text.as_deref().is_some_and(|t| {
                    t.starts_with("The vault asks ")
                        && t.ends_with(" whether the key works before it saves it.")
                })
        }),
        "OpenAI's explanation stays below its field"
    );

    // Leaving that and coming back to google shows its sentence again.
    rig.press(draw::LEAVE);
    assert!(!rig.is_open());
    rig.sent();
    rig.open();
    assert_note_above_field(&rig);

    // A note with a control character is never drawn, and the field still works.
    let mut bad_services = services("desktop");
    bad_services["result"]["providers"]["google"]["note"] = json!("two\nlines");
    let mut rig = rig_with(&google_asked(), &catalog("desktop"), &bad_services);
    rig.open();
    assert!(
        note_el(&rig).is_none(),
        "a note with a newline is never drawn"
    );
    assert!(rect_of(&rig.rt, draw::FIELD).is_some());
    assert_eq!(
        rig.sent().len(),
        1,
        "one start before opening the vault's step"
    );
    rig.vault_opens();
    rig.type_text(KEY);
    rig.key(Key::Enter);
    assert_eq!(
        rig.sent_one(),
        complete(),
        "saving still goes without a note"
    );
}

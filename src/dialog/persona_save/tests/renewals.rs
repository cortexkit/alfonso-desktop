//! Taking the newer version of a persona's base in the editor, by the keyboard
//! alone, and going back; the review and the one save; and saving an edit that
//! was opened before the service updated the persona by itself.

use alfonso_core::panes::catalog::Pick;
use alfonso_core::panes::persona_editor::draft::{BUILDS_ON, Field};
use alfonso_core::panes::persona_editor::save::SUMMARY_CHANGED;
use alfonso_core::wire::Link;

use super::*;
use crate::dialog::persona_editor::{ACTION_KEY, held_mut, use_key};
use crate::panes::catalog::renewal_scenes::{ASSISTANT, MAJOR, list_body, meal_planner, read_body};
use crate::source::persona_list;

const TAKE: &str = "Use 2.0.0";
const KEEP: &str = "Keep 1.2.0";

/// The receipt of a save that made `version` of Meal planner.
fn made(version: u64) -> Value {
    json!({"result": {"digest": NEWER, "name": meal_planner().slug.local_name(),
        "version": version}})
}

/// What the review says changed, as its headings and words.
fn reviewed(rt: &Runtime<App>) -> Vec<(&'static str, String)> {
    match &step(rt).expect("the review is open").view {
        View::Review { review, .. } => review
            .sections
            .iter()
            .map(|section| (section.heading, section.words.clone()))
            .collect(),
        _ => panic!("the review is open"),
    }
}

/// Moves the keyboard to the control `key` with Tab alone.
fn tab_to(rt: &mut Runtime<App>, key: &str) {
    for _ in 0..20 {
        if focused(rt).as_deref() == Some(key) {
            return;
        }
        hit(rt, Key::Tab);
    }
    panic!("Tab never reaches {key}");
}

#[test]
fn the_keyboard_takes_the_newer_base_and_the_save_names_its_exact_version() {
    for take in [Key::Enter, Key::Text(" ".into())] {
        let mut rt = scene("persona-renewal-editor", SIZE);
        let sent = serving(&mut rt, vec![Ok(made(4))]);
        assert!(shows(&rt, "Assistant 1.2.0") && shows(&rt, TAKE));
        let button = use_key(editor_token(&rt));
        tab_to(&mut rt, &button);
        // Takes the newer base, goes back to the persona's own, and takes the
        // newer one again, with the keyboard on the button all the time.
        for (base, offers, gone) in [
            ("Assistant 2.0.0", KEEP, TAKE),
            ("Assistant 1.2.0", TAKE, KEEP),
            ("Assistant 2.0.0", KEEP, TAKE),
        ] {
            hit(&mut rt, take.clone());
            assert!(shows(&rt, base) && shows(&rt, offers), "{take:?} {base}");
            assert!(!shows(&rt, gone), "{take:?} {base}");
            assert_eq!(focused(&rt).as_deref(), Some(button.as_str()));
        }
        assert!(sent.borrow().is_empty(), "only the draft changed");

        tab_to(&mut rt, ACTION_KEY);
        hit(&mut rt, Key::Enter);
        assert_eq!(reviewed(&rt), [(BUILDS_ON, "Assistant 2.0.0".into())]);
        assert!(sent.borrow().is_empty());

        let save = key(serial(&rt), "save");
        press(&mut rt, &save);
        settle(&mut rt, 4);
        assert_eq!(ops(&sent), [Op::CorePersonaSave]);
        let params = &sent.borrow()[0].1;
        assert_eq!(params["digest"], meal_planner().digest.as_str());
        assert_eq!(
            params["requires"],
            json!({"packages": {ASSISTANT: "2.0.0"}})
        );
        assert!(
            matches!(step(&rt).map(|step| &step.view), Some(View::Saved(_))) && !editor_open(&rt)
        );
        assert_eq!(crate::gate::take_authorized().len(), 1);
    }
}

/// The service updated the persona by itself after the edit was opened, so
/// the save makes the version after that one: its number is two higher.
#[test]
fn an_edit_opened_before_a_renewal_saves_over_the_version_it_opened() {
    let mut rt = scene("persona-renewal-editor", SIZE);
    let sent = serving(&mut rt, vec![Ok(made(5))]);
    let (window, token) = (window(&rt), editor_token(&rt));
    rt.update(move |s, tx| {
        let editor = held_mut(s, window, token).unwrap();
        assert!(editor.draft.set_text(Field::Summary, "Plans dinners."));
        editor.show_draft();
        super::super::main_pressed_as_drawn(s, window, token, tx);
    });
    settle(&mut rt, 3);
    assert_eq!(reviewed(&rt), [(SUMMARY_CHANGED, "Plans dinners.".into())]);
    let save = key(serial(&rt), "save");
    press(&mut rt, &save);
    settle(&mut rt, 4);
    assert_eq!(ops(&sent), [Op::CorePersonaSave]);
    let params = &sent.borrow()[0].1;
    assert_eq!(params["digest"], meal_planner().digest.as_str());
    assert_eq!(
        params["requires"],
        json!({"packages": {ASSISTANT: "1.2.0"}}),
        "a version nobody took isn't sent"
    );
    assert!(
        matches!(step(&rt).map(|step| &step.view), Some(View::Saved(_))) && !editor_open(&rt),
        "the save was made"
    );
    assert!(here_free(&rt));
}

/// Closing asks about a newer base that was taken, and about nothing once
/// the persona is back on its own.
#[test]
fn closing_asks_only_while_the_newer_base_is_taken() {
    let mut rt = scene("persona-renewal-editor", SIZE);
    let button = use_key(editor_token(&rt));
    tab_to(&mut rt, &button);
    hit(&mut rt, Key::Enter);
    hit(&mut rt, Key::Escape);
    assert!(shows(&rt, "Discard your changes?"));
    hit(&mut rt, Key::Escape);
    assert_eq!(focused(&rt).as_deref(), Some(button.as_str()));
    hit(&mut rt, Key::Enter);
    assert!(shows(&rt, TAKE));
    hit(&mut rt, Key::Escape);
    assert!(!editor_open(&rt));
}

const FOURTH: &str = "d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4";

/// The service's list once version 4 of Meal planner followed the version 3
/// that is being edited: made by the service by itself, or saved by a person.
fn list_after(renewed: bool) -> Value {
    let mut list = list_body(MAJOR);
    let rows = list["result"]["personas"].as_array_mut().unwrap();
    let edited = &mut rows[0];
    edited.as_object_mut().unwrap().remove("update");
    edited["latest"] = json!(false);
    edited["used_by"]["agents"][0]["version"] = json!(4);
    let mut newest = edited.clone();
    let slot = format!("{}@{FOURTH}", meal_planner().slug.local_name());
    newest["digest"] = json!(FOURTH);
    newest["selector"]["version"] = json!(FOURTH);
    newest["source"]["digest"] = json!(FOURTH);
    newest["slot"] = json!(slot);
    newest["version"] = json!(4);
    newest["latest"] = json!(true);
    if renewed {
        newest["renewed"] = json!(true);
    }
    rows.push(newest);
    list
}

/// Meal planner's version 3 open with a new summary typed, after the
/// connection dropped and came back to a service whose version 4 followed.
/// The second list holds what the Catalog itself asked for.
fn typed_then_reconnected(renewed: bool) -> (Runtime<App>, Sent, Sent) {
    let mut rt = scene("persona-renewal-editor", SIZE);
    let (sent, catalog): (Sent, Sent) = Default::default();
    let (record, listed) = (sent.clone(), catalog.clone());
    let (window, token) = (window(&rt), editor_token(&rt));
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let editor = held_mut(s, window, token).unwrap();
        assert!(editor.draft.set_text(Field::Summary, "Plans dinners."));
        editor.show_draft();
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = match op {
                Op::CorePersonaList => list_after(renewed),
                Op::CorePersonaRead => {
                    let mut read = read_body(MAJOR);
                    read["result"]["latest"] = json!(false);
                    read
                }
                Op::CorePersonaSave => made(5),
                _ => return Err(lost()),
            };
            record.borrow_mut().push((op, params));
            Ok(reply.to_string().into_bytes())
        }));
        let held = crate::shown::Shown::quiet(&mut s.data.persona_list);
        held.calls = Some(Box::new(move |op, params| {
            listed.borrow_mut().push((op, params));
            match op {
                Op::CorePersonaList => Ok(list_after(renewed).to_string().into_bytes()),
                _ => Err(lost()),
            }
        }));
        for link in [
            Link::Connected {
                modules: 1,
                ready: 1,
            },
            Link::Connecting,
            Link::Connected {
                modules: 1,
                ready: 1,
            },
        ] {
            *s.data.link = link;
            persona_list::poll(s, true);
        }
    });
    let _ = crate::gate::take_authorized();
    settle(&mut rt, 4);
    sent.borrow_mut().clear();
    rt.update(move |s, tx| {
        super::super::main_pressed_as_drawn(s, window, token, tx);
    });
    settle(&mut rt, 3);
    (rt, sent, catalog)
}

/// The service made version 4 by itself while the connection was down: the
/// edit still saves on version 3, and says who uses the persona now.
#[test]
fn an_edit_saves_after_a_reconnection_that_brought_a_renewal() {
    let (mut rt, sent, _) = typed_then_reconnected(true);
    assert_eq!(reviewed(&rt), [(SUMMARY_CHANGED, "Plans dinners.".into())]);
    assert!(shows(&rt, "Mira will use this version with the next plan."));
    let save = key(serial(&rt), "save");
    press(&mut rt, &save);
    settle(&mut rt, 4);
    let saves: Vec<Value> = sent
        .borrow()
        .iter()
        .filter(|(op, _)| *op == Op::CorePersonaSave)
        .map(|(_, params)| params.clone())
        .collect();
    assert_eq!(saves.len(), 1);
    assert_eq!(saves[0]["digest"], meal_planner().digest.as_str());
    assert_eq!(saves[0]["summary"], "Plans dinners.");
    assert!(!editor_open(&rt), "the save was made");
}

/// Somebody saved version 4 meanwhile: nothing is sent and the typed text
/// stays, and the Catalog reads its list once, for the next press on Edit….
#[test]
fn an_edit_refused_as_out_of_date_has_the_catalogs_list_read_once() {
    let (mut rt, sent, catalog) = typed_then_reconnected(false);
    assert!(shows(
        &rt,
        "Meal planner changed since it was opened. Close the editor and open its newest version."
    ));
    assert!(ops(&sent).is_empty());
    let token = editor_token(&rt);
    let window = window(&rt);
    let after = catalog.borrow().len();
    rt.update(move |s, _| {
        let editor = held_mut(s, window, token).unwrap();
        assert_eq!(editor.draft.text(Field::Summary), Some("Plans dinners."));
        for _ in 0..3 {
            persona_list::poll(s, true);
        }
    });
    settle(&mut rt, 4);
    // Once as the connection came back, and once for the refusal, whether
    // the window's own poll or the one above took it up.
    let lists = ops(&catalog);
    assert!(after <= 3 && lists.len() == 3, "{lists:?}");
    let picked = rt.state.windows.first().panes.catalog.pick.clone();
    assert!(
        matches!(picked, Some(Pick::Private(slot)) if slot.digest.as_str() == FOURTH),
        "the card is the newest version's"
    );
}

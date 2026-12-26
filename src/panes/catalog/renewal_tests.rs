//! What the Catalog's row and page of a private persona say of an update to
//! the persona it builds on, in a window, and the one read the page sends for
//! a version that came by itself.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::wire::persona_authoring::private::read_params;
use alfonso_core::wire::{Link, Op};
use rune::Runtime;
use subc_client_rs::CallError;

use super::lifecycle_scenes::{add, installed};
use super::renewal_scenes::{ASSISTANT, Sample, list_body, meal_planner, read_body};
use crate::screen_tests::buttons::scene;
use crate::screen_tests::settle;
use crate::shown::Shown;
use crate::source::persona_list;
use crate::state::App;

const SIZE: (f32, f32) = (1280., 800.);
const UPDATED: &str = "4 \u{b7} updated with Assistant 1.3.0";

fn count(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|element| element.text.as_deref() == Some(words) && !element.exiting)
        .count()
}

/// The row and the page say the same sentence, and the row speaks it.
#[test]
fn a_waiting_update_is_said_on_the_row_and_on_the_page() {
    for (name, words) in [
        (
            "persona-renewal-major",
            "Assistant 2.0.0 is out. Edit this persona to build it on that.",
        ),
        (
            "persona-renewal-refused",
            "Assistant 1.4.0 doesn\u{2019}t fit this persona yet. Edit it to see why.",
        ),
    ] {
        let rt = scene(name, SIZE);
        assert_eq!(count(&rt, words), 2, "{name}");
        let updated = rt.elements().into_iter().any(|element| {
            element
                .text
                .is_some_and(|text| text.contains("updated with"))
        });
        assert!(!updated, "a person saved this version");
        let spoken = rt.elements().into_iter().any(|element| {
            element.role == "button"
                && element.label.is_some_and(|label| {
                    label.starts_with("Meal planner") && label.ends_with(words)
                })
        });
        assert!(spoken, "{name}");
    }
}

#[test]
fn a_persona_with_nothing_waiting_has_no_line_of_it() {
    for name in ["persona-editor-private", "persona-renewal-updated"] {
        let rt = scene(name, SIZE);
        let said = rt.elements().into_iter().any(|element| {
            element
                .text
                .is_some_and(|text| text.contains(" is out. ") || text.contains(" fit this "))
        });
        assert!(!said, "{name}");
    }
    assert_eq!(count(&scene("persona-renewal-updated", SIZE), UPDATED), 1);
}

type Reads = Rc<RefCell<Vec<Op>>>;

/// The Catalog on a connection whose service lists the version that came by
/// itself; `answers` says whether it also answers the read of it.
fn connected(answers: bool) -> (Runtime<App>, Reads) {
    let mut rt = scene("persona-renewal-updated", SIZE);
    let asked: Reads = Rc::default();
    let record = asked.clone();
    rt.update(move |s, _| {
        let held = Shown::quiet(&mut s.data.persona_list);
        held.renewals = Default::default();
        held.calls = Some(Box::new(move |op, params| {
            record.borrow_mut().push(op);
            match op {
                Op::CorePersonaList => Ok(list_body(Sample::Renewed).to_string().into_bytes()),
                Op::CorePersonaRead => {
                    assert_eq!(params, read_params(&meal_planner().digest));
                    if answers {
                        Ok(read_body(Sample::Renewed).to_string().into_bytes())
                    } else {
                        Err(CallError::OutcomeUnknown("no answer came".into()))
                    }
                }
                other => panic!("{other:?}"),
            }
        }));
    });
    connect(&mut rt);
    (rt, asked)
}

fn connect(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connecting;
        persona_list::poll(s, true);
        *s.data.link = Link::Connected {
            modules: 1,
            ready: 1,
        };
        for _ in 0..3 {
            persona_list::poll(s, true);
        }
    });
    settle(rt, 4);
}

fn lists(asked: &Reads) -> usize {
    let asked = asked.borrow();
    asked
        .iter()
        .filter(|op| **op == Op::CorePersonaList)
        .count()
}

fn reads(asked: &Reads) -> usize {
    let asked = asked.borrow();
    asked
        .iter()
        .filter(|op| **op == Op::CorePersonaRead)
        .count()
}

#[test]
fn the_page_reads_a_version_that_came_by_itself_once_and_keeps_the_answer() {
    let (mut rt, asked) = connected(true);
    assert_eq!(count(&rt, UPDATED), 1);
    assert_eq!(reads(&asked), 1, "however often the page is drawn");
    connect(&mut rt);
    assert_eq!(count(&rt, UPDATED), 1);
    assert_eq!(
        reads(&asked),
        1,
        "the same version again, on a new connection"
    );
}

#[test]
fn a_read_that_fails_leaves_the_number_and_isnt_sent_again_until_a_new_connection() {
    let (mut rt, asked) = connected(false);
    assert_eq!((count(&rt, "4"), count(&rt, UPDATED)), (1, 0));
    settle(&mut rt, 6);
    assert_eq!(reads(&asked), 1);
    connect(&mut rt);
    assert_eq!(reads(&asked), 2);
}

/// A version that came by itself is read only for its own page.
#[test]
fn nothing_is_read_while_another_page_is_shown() {
    let (mut rt, asked) = connected(true);
    rt.update(|s, _| {
        Shown::quiet(&mut s.data.persona_list).renewals = Default::default();
        s.windows.scene_mut().panes.catalog.pick = None;
        persona_list::poll(s, true);
    });
    settle(&mut rt, 4);
    assert_eq!(reads(&asked), 1);
}

/// The service can make new versions of the private personas when a persona
/// they build on changes, so the list is read once more for each change of
/// an installed persona, and only while a window shows the Catalog.
#[test]
fn a_changed_installed_persona_has_the_list_read_once_more() {
    let (mut rt, asked) = connected(true);
    rt.update(move |s, _| {
        let polls = |s: &mut App, wanted: bool| {
            for _ in 0..3 {
                persona_list::poll(s, wanted);
            }
        };
        polls(s, true);
        let before = lists(&asked);
        // Something else in the Catalog changes, and a skill's version.
        installed(s, |rows| {
            add(rows, "@cortexkit/skill-for-this-test", "skill", "1.0.0")
        });
        polls(s, true);
        assert_eq!(lists(&asked), before);

        // An update, first while no window shows the Catalog.
        installed(s, |rows| {
            let row = rows.iter_mut().find(|row| row["name"] == ASSISTANT);
            row.unwrap()["version"] = "1.4.0".into();
        });
        polls(s, false);
        assert_eq!(lists(&asked), before);
        assert!(
            s.data.persona_list.list().is_some(),
            "the list shows until it is read again"
        );
        polls(s, true);
        assert_eq!(lists(&asked), before + 1);

        installed(s, |rows| rows.retain(|row| row["name"] != ASSISTANT));
        polls(s, true);
        assert_eq!(lists(&asked), before + 2, "a removal");
        installed(s, |rows| add(rows, ASSISTANT, "persona", "2.0.0"));
        polls(s, true);
        assert_eq!(lists(&asked), before + 3, "an install");
    });
}

// --- Renewal pushed by `persona.list_watch` ------------------------------------

fn meal_row(digest: &str, version: u64, latest: bool, renewed: bool) -> serde_json::Value {
    let name = "local:persona-meal-planner";
    let mut row = serde_json::json!({
        "created_at_ms": 0, "updated_at_ms": 0,
        "description": "Plans the week's meals and writes the shopping list.",
        "digest": digest, "id": name, "name": name, "latest": latest,
        "lineage": "meal-lineage", "extends": ASSISTANT, "forked_from": null,
        "selectable": true, "selector": {"package": name, "version": digest},
        "slot": format!("{name}@{digest}"), "source": {"digest": digest, "kind": "local"},
        "title": "Meal planner", "version": version,
        "used_by": {"agents": [{"agent_id": "mira", "name": "Mira", "version": version}], "slots": []},
    });
    if renewed {
        row["renewed"] = serde_json::json!(true);
    }
    row
}

fn meal_read(digest: &str, version: u64, latest: bool, base: &str, renewed: bool) -> Vec<u8> {
    let name = "local:persona-meal-planner";
    let mut body = serde_json::json!({
        "body": {
            "capabilities": [], "extends": ASSISTANT, "flows": [], "options": [],
            "prompt": "prompt.md", "skills": [],
        },
        "created_at_ms": 0, "digest": digest, "edited_from": null, "extends": ASSISTANT,
        "forked_from": null, "latest": latest, "lineage": "meal-lineage",
        "message_tool_snapshot": {}, "name": name,
        "prompt": "Plan five dinners for the week.\n",
        "requires": {"packages": {ASSISTANT: base}},
        "summary": "Plans the week's meals and writes the shopping list.",
        "title": "Meal planner", "updated_at_ms": 0, "version": version,
    });
    if renewed {
        body["renewed"] = serde_json::json!(true);
    }
    serde_json::to_vec(&serde_json::json!({"result": body})).unwrap()
}

fn has_fact_label(rt: &Runtime<App>, label: &str) -> bool {
    rt.elements().iter().any(|element| {
        element.role == "label" && element.label.as_deref() == Some(label) && !element.exiting
    })
}

fn labels(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .iter()
        .filter(|element| element.role == "label")
        .filter_map(|element| element.label.clone())
        .collect()
}

/// Agent Coordination renews a private persona after an update of its base;
/// the watch's next snapshot brings version 4, and the open page and its
/// pick move to it without a press and without a new `persona.list` read.
/// Repeating the same frame writes nothing.
#[test]
fn a_watch_snapshot_shows_a_renewal_on_the_open_page_without_a_press() {
    use alfonso_core::panes::catalog::{Chip, Pick};
    use alfonso_core::wire::persona_authoring::SlotReference;

    let d3 = "e3".repeat(32);
    let d4 = "f4".repeat(32);
    let slot_v3 = SlotReference::parse(&format!("local:persona-meal-planner@{d3}")).unwrap();
    let slot_v4 = SlotReference::parse(&format!("local:persona-meal-planner@{d4}")).unwrap();
    let before_rows = vec![meal_row(&d3, 3, true, false)];
    let after_rows = vec![meal_row(&d3, 3, false, false), meal_row(&d4, 4, true, true)];
    let v3_read = meal_read(&d3, 3, true, "1.2.0", false);
    let v4_read = meal_read(&d4, 4, true, "1.3.0", true);

    let mut rt = scene("persona-renewal-updated", SIZE);
    let asked: Reads = Rc::default();
    let record = asked.clone();
    rt.update(move |s, _| {
        let list_bytes =
            serde_json::to_vec(&serde_json::json!({"result": {"personas": before_rows}})).unwrap();
        let held = Shown::quiet(&mut s.data.persona_list);
        held.renewals = Default::default();
        held.calls = Some(Box::new(move |op, params| {
            record.borrow_mut().push(op);
            match op {
                Op::CorePersonaList => Ok(list_bytes.clone()),
                Op::CorePersonaRead => {
                    let digest = params["digest"].as_str().unwrap_or_default();
                    if digest == d4 {
                        Ok(v4_read.clone())
                    } else if digest == d3 {
                        Ok(v3_read.clone())
                    } else {
                        Err(CallError::OutcomeUnknown("unexpected digest".into()))
                    }
                }
                other => panic!("unexpected read {other:?}"),
            }
        }));
        *s.data.link = Link::Connecting;
        s.windows.scene_mut().panes.catalog.chip = Chip::Personas;
        s.windows.scene_mut().panes.catalog.pick = Some(Pick::Private(slot_v3.clone()));
    });
    connect(&mut rt);
    rt.update(|s, _| {
        crate::source::persona_list::poll(s, true);
    });
    settle(&mut rt, 6);
    assert!(
        has_fact_label(&rt, "Version: 3"),
        "open page first shows version 3"
    );

    let list_reads_before = lists(&asked);
    let frame = serde_json::json!({
        "frame": "snapshot",
        "digest": "aa11bb22cc33",
        "body": {"personas": after_rows},
    });
    rt.update(|s, _| {
        crate::source::persona_list::watch::play_frame_for_test(s, &frame);
    });
    settle(&mut rt, 8);

    assert_eq!(
        rt.state.windows.scene().panes.catalog.pick,
        Some(Pick::Private(slot_v4)),
        "open card's pick followed the renewed latest version"
    );
    assert!(
        has_fact_label(&rt, "Version: 4 · updated with Assistant 1.3.0"),
        "open card shows the renewed version and its base: labels {:?}",
        labels(&rt)
    );
    assert!(
        !has_fact_label(&rt, "Version: 3"),
        "old version gone from card"
    );
    assert_eq!(
        lists(&asked),
        list_reads_before,
        "renewal came from the watch, not a new persona.list read"
    );

    let version_held = Shown::version(&rt.state.data.persona_list);
    let first_frame = frame.clone();
    rt.update(move |s, _| {
        crate::source::persona_list::watch::play_frame_for_test(s, &first_frame);
    });
    settle(&mut rt, 4);
    assert_eq!(Shown::version(&rt.state.data.persona_list), version_held);
    assert_eq!(lists(&asked), list_reads_before);
}

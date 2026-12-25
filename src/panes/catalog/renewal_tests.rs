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

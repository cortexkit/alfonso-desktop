//! The question before a removal in a window: whom it names, that the hold
//! stays where it is when the names come, and which details it has read.

use alfonso_core::sign_ins::last_entry::{EVERYTHING, RUNNING};
use alfonso_core::sign_ins::uses::Section;
use alfonso_core::wire::Op;
use alfonso_core::wire::details::Details;
use alfonso_core::wire::head_model::Selection;
use rune::{ElementInfo, Runtime};
use serde_json::json;

use super::{row_key, scene, wait, words};
use crate::panes::sign_ins::scenes::losers::{KEY, PROVIDER, without_key};
use crate::panes::sign_ins::{held_rows, removal_needs};
use crate::screen_tests::{settle, window_of};
use crate::state::App;

const ONE: &str = "Clio uses a model that needs this key. It takes no messages until you choose \
                   another model for it.";

fn hold(rt: &Runtime<App>) -> ElementInfo {
    let key = format!("{}-hold-remove", row_key(1, Section::AiModels, KEY));
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(&key))
        .expect("the hold is drawn")
}

#[test]
fn the_question_names_who_loses_their_model() {
    for (name, said) in [
        ("sign-ins-remove-loses-one", ONE),
        (
            "sign-ins-remove-loses-two",
            "Clio and Celia use models that need this key. They take no messages until you \
             choose other models for them.",
        ),
        (
            "sign-ins-remove-loses-many",
            "Clio, Celia and 4 more use models that need this key. They take no messages until \
             you choose other models for them.",
        ),
    ] {
        let rt = scene(name, (1440., 900.));
        assert!(words(&rt, said) && words(&rt, RUNNING), "{name}");
        assert!(!words(&rt, EVERYTHING), "{name}");
    }
}

/// Until every Fonso's model is known the question says what it says of any
/// key. The names then take the room that was kept for them.
#[test]
fn the_hold_stays_where_it_is_when_the_names_come() {
    for size in [(1440., 900.), (980., 640.), (700., 700.)] {
        let mut rt = scene("sign-ins-remove-loses-many", size);
        settle(&mut rt, 4);
        let named = hold(&rt).rect;
        rt.update(|s, _| {
            for details in s.data.details.by_agent.values_mut() {
                details.head = None;
            }
        });
        settle(&mut rt, 4);
        assert!(words(&rt, EVERYTHING), "{size:?}: nobody uses it now");
        assert_eq!(hold(&rt).rect, named, "{size:?}: the hold moved");
        let clio = rt.state.model.agents[0].id.clone();
        rt.update(|s, _| {
            let details = s.data.details.by_agent.get_mut(&clio).unwrap();
            details.head = Some(("broca".into(), Selection::plain(PROVIDER, "gpt-6-luna")));
        });
        settle(&mut rt, 4);
        assert!(words(&rt, ONE), "{size:?}");
        assert_eq!(hold(&rt).rect, named, "{size:?}: the hold moved");
    }
}

#[test]
fn details_are_needed_only_while_the_last_entry_of_a_provider_is_asked_about() {
    let mut rt = scene("sign-ins-remove-loses-one", (1440., 900.));
    assert!(!removal_needs(&rt.state).is_empty());
    // Claude has another entry that works.
    rt.update(|s, _| {
        let state = &mut *s.panes.sign_ins;
        assert!(state.vault.open_row("claude"));
        state.remove = state.vault.row_key("claude");
    });
    assert!(removal_needs(&rt.state).is_empty());
    wait(&mut rt, "the usual words", |rt| words(rt, EVERYTHING));
    rt.update(|s, _| s.panes.sign_ins.remove = None);
    assert!(removal_needs(&rt.state).is_empty());
}

/// The vault's list, while the app holds it, decides what the model under a
/// message box says: nothing while a key is left, and why once it is gone. A
/// change of the list has the models read once more.
#[test]
fn a_removed_key_shows_under_the_message_box_at_once() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let mut rt = window_of((1440., 900.));
    let asked = Rc::new(RefCell::new(0));
    let count = asked.clone();
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let shown = agent.clone();
    rt.update(move |s, _| {
        crate::panes::sign_ins::scenes::rest(s);
        s.show_page("Focus");
        s.show_alone(shown.clone());
        crate::chat::scenes::running_session(s, &shown);
        let details = Details {
            head: Some((
                "thalamus-harness".into(),
                Selection::plain(PROVIDER, "gpt-6-luna"),
            )),
            runner_harness: Some("opencode2".into()),
            ..Details::default()
        };
        s.data.details.by_agent.insert(shown, details);
        s.data.model_lists.calls = Some(Box::new(move |op, _| {
            assert_eq!(op, Op::RoutingHeadChoices);
            *count.borrow_mut() += 1;
            Ok(json!({"result": {
                "catalog_version": "41", "runner_module": "thalamus-harness",
                "models": [{"provider": "anthropic", "model": "claude", "service_tiers": ["standard"]}],
            }})
            .to_string()
            .into_bytes())
        }));
    });
    settle(&mut rt, 6);
    assert_eq!(*asked.borrow(), 1);
    assert_eq!(
        rt.state.data.model_gone(&agent),
        None,
        "a key that works is left, so the list may leave it out for another reason"
    );

    rt.update(|s, _| {
        without_key(s);
        let rows = held_rows(s).expect("the picture's list is held");
        assert!(rows.iter().all(|row| row.id != KEY));
    });
    settle(&mut rt, 6);
    assert_eq!(*asked.borrow(), 2, "the models are read once more");
    let label = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("model"))
        .and_then(|e| e.label);
    assert_eq!(
        label.as_deref(),
        Some("No key or sign-in is left for this model. Choose another one.")
    );
    settle(&mut rt, 30);
    assert_eq!(*asked.borrow(), 2);
}

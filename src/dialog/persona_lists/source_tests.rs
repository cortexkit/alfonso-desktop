//! The editor's read of what its Tools, Skills and Flows tabs name and what
//! their Add pickers offer, in a window: one read for the base the persona
//! builds on, its names on the tab, the others in the Add picker, a new base
//! read again, and a failed read offered again only on a press.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use alfonso_core::panes::persona_authoring::{ComputerId, OpeningToken};
use alfonso_core::panes::persona_editor::draft::alfonso_base;
use alfonso_core::panes::persona_editor::lists::{Inputs, Kind, TRY_AGAIN};
use alfonso_core::panes::persona_editor::{Entry, Origin, Start, Tab};
use alfonso_core::wire::Op;
use alfonso_core::wire::persona_authoring::private::{KeptVersion, read_reply};
use alfonso_core::wire::persona_authoring::{
    Body, Capability, Digest, Flow, Need, PackageName, Want,
};
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::key;
use crate::dialog::Dialog;
use crate::dialog::details::tests::press;
use crate::dialog::persona_editor::{Opened as Editor, held_mut};
use crate::panes::catalog::personas::HERE;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::settle;
use crate::state::App;

const SIZE: (f32, f32) = (1280., 800.);

const SAMPLES: &str = include_str!("../../../fixtures/agent-configuration-v1.12/samples.json");

fn case(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    samples
        .get(name)
        .unwrap_or_else(|| panic!("no sample {name}"))
        .clone()
}

/// A kept version that builds on Fonso base, as `persona.read` gave it.
fn kept() -> KeptVersion {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../fixtures/persona-authoring-v1.3/save-ops.json"
    ))
    .unwrap();
    let case = &samples["samples"]["read-catalog-fork"];
    let digest = Digest::parse(case["request"]["params"]["digest"].as_str().unwrap()).unwrap();
    let reply = serde_json::to_vec(&case["reply"]).unwrap();
    read_reply(&digest, Ok(&reply)).unwrap()
}

/// What the read asks for a persona on Fonso base.
fn on_base() -> Value {
    json!({"extends": "@cortexkit/persona-base", "newPersona": true})
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
}

/// The editor, on top or under the Add picker.
fn editor(rt: &Runtime<App>) -> &Editor {
    let window = rt.state.windows.first();
    window
        .dialog
        .iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::PersonaEditor(opened) => Some(&**opened),
            _ => None,
        })
        .expect("the editor is open")
}

fn token(rt: &Runtime<App>) -> OpeningToken {
    editor(rt).token()
}

/// The params of each `agent.configuration` the stand-in service was asked,
/// in order.
type Asked = Rc<RefCell<Vec<Value>>>;

/// Stands a service in for this computer's connection that answers each
/// `agent.configuration` with the next of `answers`, and every other call,
/// and each once the answers run out, as lost.
fn serving(rt: &mut Runtime<App>, answers: Vec<Result<Value, CallError>>) -> Asked {
    let asked: Asked = Rc::default();
    let record = asked.clone();
    let answers = RefCell::new(VecDeque::from(answers));
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let lost = CallError::OutcomeUnknown("no answer came".into());
            if op != Op::CoreAgentConfiguration {
                return Err(lost);
            }
            record.borrow_mut().push(params);
            match answers.borrow_mut().pop_front() {
                Some(Ok(reply)) => Ok(serde_json::to_vec(&reply).unwrap()),
                Some(Err(error)) => Err(error),
                None => Err(lost),
            }
        }));
    });
    asked
}

/// The refusal the samples record for a slot with no private persona, as
/// it arrives live: an error frame.
fn not_found() -> CallError {
    CallError::Module(
        serde_json::from_value(case("private_persona_not_found")["reply"].clone()).unwrap(),
    )
}

/// Opens the editor on `start`, on this computer, on tab `tab`. An edit has
/// its version read, with one capability and one flow in its lists.
fn open(rt: &mut Runtime<App>, start: Start, tab: Tab) {
    rt.update(move |s, _| {
        let edits = matches!(start, Start::Edit { .. });
        let entry = Entry {
            start,
            computer: ComputerId::new(HERE),
            generation: s.data.persona_list.generation,
            origin: Origin::Catalog,
        };
        let window = s.windows.first_id();
        let mut opened = crate::dialog::persona_editor::opened_over(
            s,
            window,
            entry,
            Some("Studio".into()),
            String::new(),
        )
        .on(tab);
        if edits {
            let body = Body {
                capabilities: vec![Capability::new("code.read/v1", Want::Mandatory).unwrap()],
                extends: None,
                flows: vec![Flow {
                    flow: PackageName::parse("@example/flow-inherited").unwrap(),
                    need: Need::Optional,
                }],
                options: Vec::new(),
                prompt: "prompt.md".into(),
                skills: Vec::new(),
                unshown: Default::default(),
            };
            opened = opened.with_lists(&body, Inputs::default());
            assert!(opened.draft.load(kept().base()));
        }
        s.open_dialog(window, Dialog::PersonaEditor(Box::new(opened)));
    });
    settle(rt, 4);
}

fn edit_sample() -> Start {
    Start::Edit {
        slot: kept().base().slot(),
        title: "Config Notes".into(),
    }
}

fn open_add(rt: &mut Runtime<App>, kind: Kind) {
    let (window, token) = (rt.state.windows.first_id(), token(rt));
    rt.update(move |s, _| super::open_add(s, window, token, kind));
    settle(rt, 4);
}

/// An edit reads once what a persona on its base may list; its tab shows
/// each entry by the service's name, and Add tools… offers the tool groups
/// the persona doesn't list.
#[test]
fn an_edit_shows_served_names_and_offers_the_others() {
    let mut rt = scene("persona-editor-update", SIZE);
    open(&mut rt, edit_sample(), Tab::Tools);
    let asked = serving(
        &mut rt,
        vec![Ok(case("private_persona_configuration")["reply"].clone())],
    );
    settle(&mut rt, 4);
    assert_eq!(*asked.borrow(), [on_base()]);
    assert!(shows(&rt, "Code reading"));
    assert!(shows(&rt, "Reads file contents, whole or by line range."));
    assert!(!shows(&rt, "code.read/v1"), "the tag gives way to the name");

    open_add(&mut rt, Kind::Tools);
    for words in ["Code search", "Shell commands", "Web search"] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(!shows(&rt, Kind::Tools.unread()));
    assert_eq!(asked.borrow().len(), 1, "one read per opening");
}

/// A new persona that builds on nothing is offered everything a persona may
/// list, and what it may add is read again for each base picked.
#[test]
fn a_new_persona_is_offered_what_it_may_list_with_and_without_a_base() {
    let mut rt = scene("persona-editor-update", SIZE);
    let served = case("catalog_persona_checked_served")["reply"].clone();
    open(&mut rt, Start::New, Tab::Persona);
    let asked = serving(
        &mut rt,
        vec![Ok(served.clone()), Ok(served), Err(not_found())],
    );
    settle(&mut rt, 4);
    assert_eq!(*asked.borrow(), [json!({"newPersona": true})]);
    let offers_search = |rt: &Runtime<App>| {
        editor(rt)
            .inputs
            .offered
            .of(Kind::Tools)
            .iter()
            .any(|served| served.title == "Code search")
    };
    assert!(offers_search(&rt));

    let (window, token) = (rt.state.windows.first_id(), token(&rt));
    let build_on = move |rt: &mut Runtime<App>, base| {
        rt.update(move |s, _| {
            let editor = held_mut(s, window, token).expect("the editor is open");
            assert!(editor.draft.set_builds_on(base));
        });
        settle(rt, 4);
    };
    build_on(&mut rt, Some(alfonso_base()));
    assert_eq!(asked.borrow()[1..], [on_base()]);
    assert!(offers_search(&rt));
    build_on(&mut rt, None);
    assert_eq!(asked.borrow()[2..], [json!({"newPersona": true})]);
    assert_eq!(
        editor(&rt).inputs,
        Inputs::default(),
        "the old base's names go, whatever comes of the next read"
    );
}

/// A refused read leaves the rows by their tags and the Add picker saying
/// its list couldn't be read; nothing is asked again until Try again, which
/// asks once.
#[test]
fn a_refused_read_is_offered_again_only_on_try_again() {
    let mut rt = scene("persona-editor-update", SIZE);
    open(&mut rt, edit_sample(), Tab::Tools);
    let asked = serving(
        &mut rt,
        vec![
            Err(not_found()),
            Ok(case("private_persona_configuration")["reply"].clone()),
        ],
    );
    settle(&mut rt, 4);
    assert!(shows(&rt, "code.read/v1"), "a row keeps its tag");
    assert_eq!(editor(&rt).inputs, Inputs::default());

    open_add(&mut rt, Kind::Tools);
    assert!(shows(&rt, "The tool list couldn\u{2019}t be read."));
    assert!(shows(&rt, TRY_AGAIN));
    settle(&mut rt, 6);
    assert_eq!(asked.borrow().len(), 1, "nothing is asked again by itself");

    let try_again = key(token(&rt), Kind::Tools, "try-again");
    press(&mut rt, &try_again);
    settle(&mut rt, 4);
    assert_eq!(asked.borrow().len(), 2, "Try again asks once");
    assert!(!shows(&rt, Kind::Tools.unread()));
    for words in ["Code search", "Shell commands", "Web search"] {
        assert!(shows(&rt, words), "{words}");
    }
}

/// The Options tab lists what the base gives the persona, from the same
/// answer as the names, and drops it with the base.
#[test]
fn the_options_tab_shows_what_the_base_gives() {
    let runs: Value = serde_json::from_str(include_str!(
        "../../../fixtures/persona-installed-run-1222/installed-catalog-run.json"
    ))
    .unwrap();
    let reply = |params: Value| {
        let run = runs.as_array().unwrap().iter().find(|run| {
            run["request"] == json!({"method": "agent.configuration", "params": params.clone()})
        });
        run.expect("a recorded read")["reply"].clone()
    };
    let mut rt = scene("persona-editor-update", SIZE);
    open(&mut rt, Start::New, Tab::Advanced);
    serving(
        &mut rt,
        vec![
            Ok(reply(json!({"newPersona": true}))),
            Ok(reply(on_base())),
            Ok(reply(json!({"newPersona": true}))),
        ],
    );
    settle(&mut rt, 4);
    assert!(!shows(&rt, "From Fonso base"));
    let (window, token) = (rt.state.windows.first_id(), token(&rt));
    for (base, given) in [(Some(alfonso_base()), true), (None, false)] {
        rt.update(move |s, _| {
            let editor = held_mut(s, window, token).expect("the editor is open");
            editor.open_options();
            assert!(editor.draft.set_builds_on(base));
        });
        settle(&mut rt, 4);
        assert_eq!(shows(&rt, "From Fonso base"), given);
        assert_eq!(shows(&rt, "Replies"), given);
    }
}

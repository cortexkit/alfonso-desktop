//! The editor against every request of a run on a real computer's packages
//! (`fixtures/persona-installed-run-1222`): what its Add pickers offer, what
//! it declares for each entry, that it reads every answer, and that a copy
//! and an edit send back everything they don't change.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::super::*;
use crate::panes::persona_editor::Start;
use crate::panes::persona_editor::lists::{Kind, Lists};
use crate::wire::agent_configuration::for_new;
use crate::wire::persona_authoring::private::{
    Content, Edit, EditDraft, Fork, Installed, InstalledSelection, PackageKind, RequestKey, Write,
    list_reply, read_original_reply, read_reply,
};
use crate::wire::persona_authoring::{Digest, ExactVersion, PackageName, Slug};

struct Call {
    method: String,
    params: Value,
    reply: Vec<u8>,
}

fn run() -> Vec<Call> {
    let rows: Vec<Value> = serde_json::from_str(fixture!(
        "persona-installed-run-1222/installed-catalog-run.json"
    ))
    .unwrap();
    assert_eq!(rows.len(), 103);
    rows.into_iter()
        .map(|row| Call {
            method: row["request"]["method"].as_str().unwrap().into(),
            params: row["request"]["params"].clone(),
            reply: serde_json::to_vec(&row["reply"]).unwrap(),
        })
        .collect()
}

/// The answers for a new persona, each with the base it was asked for.
fn new_personas(run: &[Call]) -> Vec<(Option<Base>, Inputs)> {
    run.iter()
        .filter(|call| call.params.get("newPersona").is_some())
        .map(|call| {
            let base = call
                .params
                .get("extends")
                .map(|base| Base::Catalog(PackageName::parse(base.as_str().unwrap()).unwrap()));
            let asked = about(Some(base.as_ref())).unwrap();
            assert_eq!(asked.params(), call.params, "asked for as the app asks");
            (base, inputs(&for_new(&call.reply).unwrap()))
        })
        .collect()
}

fn all(offered: &[&Served]) -> Vec<String> {
    offered.iter().map(|served| served.id.clone()).collect()
}

/// What `entries` declare, whatever their delivery: the run asks for skills
/// by search and the editor starts them in the instructions.
fn declared(entries: &Value) -> BTreeSet<String> {
    entries
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let mut entry = entry.clone();
            entry.as_object_mut().unwrap().remove("delivery");
            entry.to_string()
        })
        .collect()
}

/// A new persona that adds everything the pickers offer declares exactly what
/// the run saved: each flow by its package, and each GitHub skill with the
/// commit and digest the answer gave.
#[test]
fn a_new_persona_with_everything_offered_declares_what_the_run_saved() {
    let run = run();
    let created: Vec<&Value> = run
        .iter()
        .filter(|call| call.method == "persona.save" && call.params.get("skills").is_some())
        .map(|call| &call.params)
        .collect();
    let answers = new_personas(&run);
    assert_eq!((answers.len(), created.len()), (3, 3));
    for ((base, inputs), saved) in answers.iter().zip(created) {
        assert_eq!(json!(base.as_ref().map(Base::as_str)), saved["extends"]);
        let mut lists = Lists::new(&Start::New);
        for kind in [Kind::Tools, Kind::Skills, Kind::Flows] {
            let chosen = all(&lists.offered(kind, &inputs.offered));
            assert_eq!(
                chosen.len(),
                inputs.offered.of(kind).len(),
                "none is hidden"
            );
            assert_eq!(
                lists.add(kind, &chosen, &inputs.offered),
                !chosen.is_empty()
            );
            assert!(lists.offered(kind, &inputs.offered).is_empty());
        }
        let (skills, flows) = (lists.skills().unwrap(), lists.flows().unwrap());
        assert_eq!(declared(&json!(skills)), declared(&saved["skills"]));
        assert_eq!(declared(&json!(flows)), declared(&saved["flows"]));
    }
}

/// A copy of each installed persona is offered what its base leaves open and
/// the persona doesn't list itself, so there is something to add.
#[test]
fn a_copy_is_offered_what_its_source_and_its_base_leave_open() {
    let run = run();
    let answers = new_personas(&run);
    let mut copies = 0;
    for call in run
        .iter()
        .filter(|call| call.method == "persona.read" && call.params.get("name").is_some())
    {
        let text = |key: &str| call.params[key].as_str().unwrap();
        let name = PackageName::parse(text("name")).unwrap();
        let version = ExactVersion::parse(text("version")).unwrap();
        let source = read_original_reply(&name, &version, Ok(&call.reply)).unwrap();
        let body = source.body();
        let Some((_, inputs)) = answers.iter().find(|(base, _)| *base == body.extends) else {
            // Built on a session persona, which the run asked nothing about.
            continue;
        };
        copies += 1;
        let mut lists = Lists::new(&Start::ForkCatalog {
            release: crate::wire::persona_authoring::private::ForkedFrom { name, version },
            title: source.title().into(),
        });
        assert!(lists.load(body));
        let own: BTreeSet<String> = lists.ids(Kind::Flows).into_iter().collect();
        let offered: BTreeSet<String> = all(&lists.offered(Kind::Flows, &inputs.offered))
            .into_iter()
            .collect();
        let served: BTreeSet<String> = inputs
            .offered
            .flows
            .iter()
            .map(|flow| flow.id.clone())
            .collect();
        assert_eq!(offered, served.difference(&own).cloned().collect());
        assert!(!offered.is_empty(), "{}: nothing to add", source.title());
    }
    assert_eq!(copies, 4, "the four that build on nothing or on the base");
}

#[test]
fn every_answer_of_the_run_reads() {
    let (mut kept, mut lists) = (0, 0);
    for call in run() {
        match call.method.as_str() {
            "agent.configuration" => {
                for_new(&call.reply).unwrap();
            }
            "persona.read" if call.params.get("digest").is_some() => {
                let digest = Digest::parse(call.params["digest"].as_str().unwrap()).unwrap();
                read_reply(&digest, Ok(&call.reply)).unwrap();
                kept += 1;
            }
            "persona.list" => {
                list_reply(Ok(&call.reply)).unwrap();
                lists += 1;
            }
            _ => {}
        }
    }
    assert_eq!((kept, lists), (17, 1));
}

/// The members of a save that carry a persona's content, as `read` answered
/// them, with the summary the person changed.
fn content(read: &[u8]) -> Value {
    let read: Value = serde_json::from_slice(read).unwrap();
    let read = &read["result"];
    json!({"body": read["body"], "prompt": read["prompt"], "requires": read["requires"],
        "summary": "Mine.", "title": read["title"]})
}

fn sent(write: &Write) -> Value {
    let params = write.params();
    let mut sent = json!({});
    for member in ["body", "prompt", "requires", "summary", "title"] {
        sent[member] = params[member].clone();
    }
    sent
}

fn new_summary(of: &Content) -> EditDraft {
    EditDraft {
        summary: "Mine.".into(),
        ..EditDraft::of(of)
    }
}

fn key() -> RequestKey {
    RequestKey::new("the-key").unwrap()
}

/// A copy of any installed persona with one change sends the whole rest of
/// it as it was read: when it applies, what it implements and how demanding
/// its work is, too, which the editor doesn't show.
#[test]
fn a_changed_copy_of_each_installed_persona_keeps_all_the_rest() {
    let mut copies = 0;
    for call in run()
        .iter()
        .filter(|call| call.method == "persona.read" && call.params.get("name").is_some())
    {
        let text = |key: &str| call.params[key].as_str().unwrap();
        let name = PackageName::parse(text("name")).unwrap();
        let version = ExactVersion::parse(text("version")).unwrap();
        let source = read_original_reply(&name, &version, Ok(&call.reply)).unwrap();
        let selection = InstalledSelection {
            revision: 1,
            installed: vec![Installed {
                name: name.clone(),
                kind: PackageKind::Persona,
                version: text("version").into(),
            }],
        };
        let slug = Slug::parse("a-copy").unwrap();
        let fork = Fork::catalog(slug, name, version, &selection, None, key())
            .and_then(|fork| fork.changed(&source, &new_summary(&source), Some(&selection)))
            .unwrap();
        assert_eq!(sent(&Write::Fork(fork)), content(&call.reply));
        copies += 1;
    }
    assert_eq!(copies, 7);
}

/// The same for an edit of each version the run kept.
#[test]
fn an_edit_of_each_kept_version_keeps_all_the_rest() {
    let mut edits = 0;
    for call in run()
        .iter()
        .filter(|call| call.method == "persona.read" && call.params.get("digest").is_some())
    {
        let digest = Digest::parse(call.params["digest"].as_str().unwrap()).unwrap();
        let kept = read_reply(&digest, Ok(&call.reply)).unwrap();
        let base = kept.base();
        let edit = Edit::new(base, &new_summary(base), None, key()).unwrap();
        assert!(!edit.is_unchanged());
        assert_eq!(sent(&Write::Edit(edit)), content(&call.reply));
        edits += 1;
    }
    assert_eq!(edits, 17);
}

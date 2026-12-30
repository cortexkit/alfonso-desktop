use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::panes::persona_editor::{Start, served};
use crate::wire::agent_configuration::{agent_configuration_reply, for_new};
use crate::wire::cloud_catalog::browse;
use crate::wire::persona_authoring::private::{
    Create, FlatDraft, RequestKey, SaveForAgent, Write, edit_pins, read_reply, save_for_agent_reply,
};
use crate::wire::persona_authoring::publish::{PrepareFailure, PrepareRelease, prepare_reply};
use crate::wire::persona_authoring::{Digest, Need, SkillDelivery, Slug};
use crate::wire::projects::{kinds, publishers::Publisher, review::Code};

fn sample(name: &str) -> Value {
    let data: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/persona-authoring-v1.7/folder-skills.json"
    ))
    .unwrap();
    data["samples"][name].clone()
}

/// The Add recording contains only skill fields; the setup supplies the
/// unrelated, empty lists required by the full configuration reader.
fn add_list() -> ServedLists {
    let mut reply = sample("add-list")["reply"].clone();
    for kind in ["capabilities", "flows"] {
        reply["result"][kind] = json!([]);
        reply["result"]["other"][kind] = json!([]);
    }
    served::inputs(&for_new(&serde_json::to_vec(&reply).unwrap()).unwrap()).offered
}

#[test]
fn folder_add_uses_the_pin_and_a_second_press_is_inert() {
    let offered = add_list();
    let mut lists = Lists::new(&Start::New);
    assert_eq!(offered.skills.len(), 2);
    assert!(offered.skills.iter().all(|skill| skill.local));
    assert_eq!(offered.skills[0].id, "checklists");
    let picked = ["release-notes".into()];
    assert!(lists.add(Kind::Skills, &picked, &offered));
    assert!(!lists.add(Kind::Skills, &picked, &offered));
    assert_eq!(lists.revision(), 1);
    assert_eq!(lists.offered(Kind::Skills, &offered)[0].id, "checklists");
    assert_eq!(
        serde_json::to_value(lists.skills().unwrap()).unwrap(),
        json!([
            {"skill":"release-notes", "need":"optional", "delivery":"pinned"}
        ])
    );
}

#[test]
fn recorded_folder_persona_saves_and_reopens_without_a_package_requirement() {
    let read = sample("read");
    let digest = Digest::parse(read["request"]["params"]["digest"].as_str().unwrap()).unwrap();
    let kept = read_reply(&digest, Ok(&serde_json::to_vec(&read["reply"]).unwrap())).unwrap();
    let base = kept.base();
    let mut reopened = Lists::new(&Start::Edit {
        slot: base.slot(),
        title: base.title().into(),
    });
    assert!(reopened.load(base.body()));
    let rows = reopened.rows(Kind::Skills, &add_list()).unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| row.title.as_str())
            .collect::<Vec<_>>(),
        ["Release Notes", "never-here"]
    );
    assert_eq!(rows[1].need, Need::Mandatory);
    assert!(
        edit_pins(base, base.body(), None, None)
            .unwrap()
            .requires
            .packages
            .0
            .is_empty()
    );

    let offered = add_list();
    let mut draft = Lists::new(&Start::New);
    assert!(draft.add(Kind::Skills, &["release-notes".into()], &offered));
    assert!(draft.set_need(Kind::Skills, "release-notes", Need::Recommended));
    let mut skills = draft.skills().unwrap().to_vec();
    assert_eq!(skills[0].shown_delivery(), SkillDelivery::Pinned);
    // The sample also kept a declaration for a folder that was never here.
    skills.push(reopened.skills().unwrap()[1].clone());
    let save = sample("save");
    let write = Write::Create(
        Create::new(
            FlatDraft {
                capabilities: vec![],
                extends: None,
                flows: vec![],
                options: vec![],
                prompt: base.prompt().into(),
                skills,
                slug: Slug::parse("folder-skills").unwrap(),
                summary: base.summary().into(),
                title: base.title().into(),
            },
            None,
            RequestKey::new("save-folders").unwrap(),
        )
        .unwrap(),
    );
    let write = SaveForAgent::new(write, "agent_sample_notes", None).unwrap();
    assert_eq!(write.params(), save["request"]["params"]);
    let reply =
        save_for_agent_reply(&write, Ok(&serde_json::to_vec(&save["reply"]).unwrap())).unwrap();
    assert_eq!(reply.receipt.slot().digest, digest);
}

#[test]
fn recorded_fonso_page_still_takes_skills_only_from_the_inventory() {
    let mut reply = sample("page-after")["reply"].clone();
    assert!(reply["result"]["skills"][0]["delivery"].is_null());
    reply["result"]
        .as_object_mut()
        .unwrap()
        .remove("skillInventory");
    reply["result"]["persona"] = json!({"id":"local:persona-folder-skills", "version":null});
    for kind in ["capabilities", "flows"] {
        reply["result"][kind] = json!([]);
        reply["result"]["other"][kind] = json!([]);
    }
    let page = agent_configuration_reply(Ok(serde_json::to_vec(&reply).unwrap())).unwrap();
    assert!(page.skill_inventory.is_none());
    assert_eq!(page.skills().count(), 0);
}

#[test]
fn shortened_fonso_page_does_not_claim_a_complete_inventory() {
    let mut reply = sample("page-after")["reply"].clone();
    reply["result"]["persona"] = json!({"id":"local:persona-folder-skills", "version":null});
    for kind in ["capabilities", "flows"] {
        reply["result"][kind] = json!([]);
        reply["result"]["other"][kind] = json!([]);
    }
    let page = agent_configuration_reply(Ok(serde_json::to_vec(&reply).unwrap())).unwrap();
    // The producer's handler always supplies unavailableSources; this recording
    // was shortened and cannot establish a complete inventory without it.
    assert!(
        reply["result"]["skillInventory"]
            .get("unavailableSources")
            .is_none()
    );
    assert!(page.skill_inventory.is_none());
    assert_eq!(page.skills().count(), 0);
}

#[test]
fn recorded_publish_refusal_names_the_folder_skills() {
    let sample = sample("publish-refused");
    let fields = &sample["request"]["params"];
    let text = |name: &str| fields[name].as_str().unwrap();
    let request = PrepareRelease::new(
        Digest::parse(text("digest")).unwrap(),
        &Publisher {
            scope: format!("@{}", text("scope")),
            registry: String::new(),
        },
        None,
        text("license").into(),
        text("source").into(),
        RequestKey::new(text("request_key")).unwrap(),
    )
    .unwrap();
    let refusal = CallError::Module(serde_json::from_value(sample["reply"].clone()).unwrap());
    let Err(PrepareFailure::Refused(refusal)) = prepare_reply(&request, Err(&refusal)) else {
        panic!("expected a refusal")
    };
    assert_eq!(
        crate::panes::persona_publish::prepare::refused(&refusal, "Triage", None),
        "This persona uses skills from folders on this computer. Take them out to publish it. release-notes and never-here."
    );
}

fn release() -> PackageRef {
    PackageRef {
        package: "@example/skill-check".into(),
        version: "1.0.0".into(),
    }
}

fn inventory(here: &str) -> Answer<Vec<Installed>> {
    let reply = json!({"result":{"packages":[{
        "kind":"skill", "name":release().package, "version":"1.0.0", "here":here, "pinned":true,
        "publisher":{"scope":"@example", "first_party":false}, "used_by":{"agents":[], "projects":[]}
    }]}});
    Answer::Read(kinds::installed_reply(&serde_json::to_vec(&reply).unwrap()).unwrap())
}

#[test]
fn a_refused_install_cannot_add_even_if_the_skill_is_ready() {
    let release = release();
    let ready = inventory("active");
    assert!(!ready_after(
        &release,
        &release,
        &State::StatusRefused(Code::InvalidParams),
        Some(&ready)
    ));
}

#[test]
fn only_the_confirmed_release_ready_here_can_be_added() {
    let release = release();
    let ready = inventory("active");
    let applied = State::Applied { generation: 1 };
    assert!(!ready_after(&release, &release, &State::Sent, Some(&ready)));
    assert!(!ready_after(
        &release,
        &release,
        &applied,
        Some(&inventory("waiting"))
    ));
    assert!(!ready_after(
        &PackageRef {
            version: "2.0.0".into(),
            ..release.clone()
        },
        &release,
        &applied,
        Some(&ready)
    ));
    assert!(ready_after(&release, &release, &applied, Some(&ready)));
}

#[test]
fn search_uses_names_and_summaries_and_excludes_installed_catalog_skills() {
    let json = json!({"schema":"ck-catalog-browse/v1", "next_cursor":null, "packages":[{
        "kind":"skill", "name":release().package, "latest_version":"1.0.0", "title":"Check a change",
        "summary":"Find problems in release notes.", "published_at":"2026-12-10T09:00:00Z", "first_party":false
    }]});
    let packages = browse::decode(&serde_json::to_vec(&json).unwrap())
        .unwrap()
        .packages;
    let offered = add_list();
    let lists = Lists::new(&Start::New);
    let empty = Answer::Read(vec![]);
    let found = choices(&lists, &offered, &packages, Some(&empty), "RELEASE notes");
    assert_eq!(found.local[0].id, "release-notes");
    assert_eq!(found.catalog[0].name, release().package);
    assert!(
        choices(
            &lists,
            &offered,
            &packages,
            Some(&inventory("active")),
            "notes"
        )
        .catalog
        .is_empty()
    );
    let found = choices(&lists, &offered, &[], None, "reviews");
    assert_eq!(found.local[0].id, "checklists");
    assert!(found.catalog.is_empty());
    let found = choices(&lists, &offered, &packages, Some(&empty), "no match");
    assert!(found.local.is_empty() && found.catalog.is_empty());
}

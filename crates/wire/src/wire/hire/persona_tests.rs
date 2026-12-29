//! Prefrontal's `hire-persona-v1` samples as the app reads and sends them:
//! a proposal's persona from the Catalog with the lists it offers, a
//! persona the head wrote with the changes it proposes, the approval that
//! sends the person's picks, and the refusals of picks.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subc_client_rs::CallError;

use super::persona::Change;
use super::*;
use crate::wire::asks;

const SAMPLES: &str = include_str!("../../../../../fixtures/hire-persona-v1.10/samples.json");
const SUMS: &str = include_str!("../../../../../fixtures/hire-persona-v1.10/SHA256SUMS");
const CONFIGURATION: &str =
    include_str!("../../../../../fixtures/agent-configuration-v1.5/samples.json");

fn case(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).expect("the pinned samples");
    samples
        .get(name)
        .unwrap_or_else(|| panic!("no sample {name}"))
        .clone()
}

/// The open proposal a sampled `ask.list_pending_for_user` reply carries.
fn listed(name: &str) -> (crate::model::Ask, Proposed) {
    let body = serde_json::to_vec(&case(name)["reply"]).unwrap();
    let (rows, unreadable) = asks::pending(&body).unwrap();
    assert!(unreadable.is_empty(), "{name}");
    let ask = rows[0].ask.clone();
    let Some(Decision::Hire(proposed)) = ask.hire.clone() else {
        panic!("{name} proposes a hire");
    };
    (ask, proposed)
}

fn module_error(reply: &Value) -> CallError {
    CallError::Module(serde_json::from_value(reply.clone()).unwrap())
}

#[test]
fn the_pinned_hire_persona_samples_are_the_producers_bytes() {
    let listed = SUMS
        .lines()
        .find_map(|line| {
            line.split_once("  ")
                .filter(|(_, path)| *path == "samples.json")
        })
        .map(|(sum, _)| sum.to_owned());
    assert_eq!(listed, Some(hex::encode(Sha256::digest(SAMPLES))));
}

/// A Catalog persona's card names its package and version, and every list
/// it offers with how many options each takes.
#[test]
fn a_catalog_hire_card_reads_its_persona_and_the_lists_it_offers() {
    let (_, proposed) = listed("catalog-card-with-picks");
    assert_eq!(
        proposed.persona,
        Persona::Catalog(persona::Package {
            package: "@cortexkit/hire-persona".into(),
            version: Some("1.0.0".into()),
        })
    );
    assert_eq!(proposed.persona_digest, None);
    assert!(proposed.configuration.is_empty());
    let lists: Vec<_> = proposed
        .picks
        .iter()
        .map(|section| {
            let options: Vec<_> = section
                .options
                .iter()
                .map(|option| (option.id.as_str(), option.label.as_str()))
                .collect();
            (
                section.key.as_str(),
                section.label.as_str(),
                section.min,
                section.max,
                options,
            )
        })
        .collect();
    assert_eq!(
        lists,
        [
            (
                "calendar",
                "Calendars this pack may read",
                1,
                3,
                vec![
                    ("also-bound", "Work calendar"),
                    ("cal-personal", "Personal (iCloud)"),
                    ("cal-shared", "Shared calendar"),
                ]
            ),
            (
                "digest",
                "Room for the daily digest",
                1,
                1,
                vec![("room-planning", "Planning"), ("room-updates", "Updates")]
            ),
        ]
    );
    assert!(proposed.changeable());
    // The head's own proposal names the package without its version.
    let asked = &case("catalog-proposal")["request"]["params"]["persona"];
    assert_eq!(
        Persona::read(asked),
        Some(Persona::Catalog(persona::Package {
            package: "@cortexkit/hire-persona".into(),
            version: None,
        }))
    );
}

/// Approve goes with the person's picks exactly as the sample records them,
/// each list's in the order picked, and Prefrontal's answer reads as taken.
#[test]
fn approving_a_catalog_hire_sends_the_picks_as_sampled() {
    let sample = case("catalog-approve-with-picks");
    let params = &sample["request"]["params"];
    let selections: Selections = [
        (
            "calendar".to_owned(),
            vec!["cal-personal".to_owned(), "also-bound".to_owned()],
        ),
        ("digest".to_owned(), vec!["room-updates".to_owned()]),
    ]
    .into();
    let request = approve_picked(
        params["requestID"].as_str().unwrap(),
        &selections,
        params["answeredAt"].as_i64().unwrap(),
    );
    assert_eq!(request.op().name(), sample["request"]["method"]);
    assert_eq!(request.params(), params);
    let reply = serde_json::to_vec(&sample["reply"]).unwrap();
    assert_eq!(answer_reply(Ok(reply)), Ok(()));
}

/// Prefrontal's refusals of picks come bare, as module errors, and read in
/// words; the proposal stays open.
#[test]
fn refused_picks_read_in_words() {
    for (name, words) in [
        (
            "catalog-approve-picks-required",
            "Choose the required install options before you approve this hire.",
        ),
        (
            "catalog-approve-pick-invalid",
            "Those choices don\u{2019}t match the options on this hire card.",
        ),
    ] {
        let reply = &case(name)["reply"];
        assert!(reply.get("result").is_none(), "{name} is bare");
        let refused = answer_reply(Err(module_error(reply))).unwrap_err();
        assert_eq!(refused.reason, words, "{name}");
        assert!(!refused.closed && !refused.maybe_sent, "{name}");
    }
}

/// A persona the head wrote reads with its title, summary and base, the
/// digest its text was filed under, and the changes it proposes; its text
/// is the card's one Markdown attachment.
#[test]
fn a_written_persona_reads_with_its_digest_and_changes() {
    let (ask, proposed) = listed("desktop-pending-compose");
    let decision = &case("desktop-pending-compose")["reply"]["result"][0]["hireDecision"];
    let Persona::Composed(composed) = &proposed.persona else {
        panic!("a written persona");
    };
    assert_eq!(composed.title, "Issue Triage");
    assert_eq!(
        composed.summary.as_deref(),
        Some("Triage recurring reports")
    );
    assert_eq!(composed.extends.as_deref(), Some("swe-head"));
    assert_eq!(composed.compose, decision["persona"]["compose"]);
    assert_eq!(
        proposed.persona_digest.as_deref(),
        decision["persona_digest"].as_str()
    );
    assert_eq!(
        proposed.configuration,
        [Change {
            raw: json!({"checked": false, "id": "code.read/v1", "kind": "capability"}),
            kind: "capability".into(),
            id: "code.read/v1".into(),
            checked: Some(false),
        }]
    );
    assert!(proposed.picks.is_empty());
    assert_eq!(ask.attachments.len(), 1);
}

/// A changed hire on the written persona sends it back as the head wrote
/// it, with its digest and the proposed changes, member for member.
#[test]
fn a_changed_hire_copies_a_written_persona_unchanged() {
    let (_, proposed) = listed("desktop-pending-compose");
    let decision = &case("desktop-pending-compose")["reply"]["result"][0]["hireDecision"];
    let Persona::Composed(composed) = &proposed.persona else {
        panic!("a written persona");
    };
    let hire = Hire {
        name: proposed.name.clone(),
        tag: proposed.tag.clone(),
        persona: HirePersona::Composed {
            compose: composed.compose.clone(),
            digest: proposed.persona_digest.clone(),
        },
        configuration: proposed
            .configuration
            .iter()
            .map(|change| change.raw.clone())
            .collect(),
        purpose: proposed.purpose.clone(),
        harness: proposed.harness.clone(),
        model: proposed.model.clone().unwrap(),
        placement: proposed.placement.clone().unwrap(),
        proposal: Some("ask-persona-sample".into()),
        avatar: None,
        start_folder: proposed.start_folder.clone(),
    };
    let params = super::hire(&hire, "key").params().clone();
    for field in [
        "name",
        "tag",
        "persona",
        "persona_digest",
        "configuration",
        "purpose",
        "harness",
        "model",
        "placement",
        "start_folder",
    ] {
        assert_eq!(params[field], decision[field], "{field}");
    }
    assert_eq!(params["proposal"], "ask-persona-sample");
}

/// A hire with changes to its persona's own choices is the request
/// Prefrontal's configuration samples record.
#[test]
fn a_hire_with_changes_is_the_sampled_request() {
    let samples: Value = serde_json::from_str(CONFIGURATION).unwrap();
    let params = &samples["hire_with_configuration"]["request"]["params"];
    let text = |key: &str| params[key].as_str().unwrap().to_owned();
    let hire = Hire {
        name: text("name"),
        tag: text("tag"),
        persona: HirePersona::ById(text("persona")),
        configuration: params["configuration"].as_array().unwrap().clone(),
        purpose: Some(text("purpose")),
        harness: text("harness"),
        model: serde_json::from_value(params["model"].clone()).unwrap(),
        placement: Placement::read(&params["placement"]).unwrap(),
        proposal: None,
        avatar: None,
        start_folder: params["start_folder"].as_str().map(str::to_owned),
    };
    assert_eq!(super::hire(&hire, &text("request_key")).params(), params);
}

/// A hire with a private persona is the request each sample records that names
/// a version, and every sample's answer reads as Prefrontal gave it.
#[test]
fn a_hire_with_a_private_persona_is_the_sampled_request() {
    let missing =
        include_str!("../../../../../fixtures/hire-persona-v1.10/private-dependency.json");
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    let mut cases: Vec<(String, Value)> = samples
        .as_object()
        .unwrap()
        .iter()
        .filter(|(name, _)| name.starts_with("private-"))
        .map(|(name, case)| (name.clone(), case.clone()))
        .collect();
    cases.push(("dependency".into(), serde_json::from_str(missing).unwrap()));
    let mut sent = Vec::new();
    let mut codes = Vec::new();
    for (name, case) in &cases {
        let params = &case["request"]["params"];
        let text = |key: &str| params[key].as_str().unwrap().to_owned();
        // The app always names the version, and never a digest beside it.
        if params["persona"]["version"].is_string() && params.get("persona_digest").is_none() {
            let hire = Hire {
                name: text("name"),
                tag: text("tag"),
                persona: HirePersona::Private {
                    selector: params["persona"].clone(),
                },
                configuration: Vec::new(),
                purpose: Some(text("purpose")),
                harness: text("harness"),
                model: serde_json::from_value(params["model"].clone()).unwrap(),
                placement: Placement::read(&params["placement"]).unwrap(),
                proposal: None,
                avatar: None,
                start_folder: None,
            };
            let request = super::hire(&hire, &text("request_key"));
            assert_eq!(
                request.body(),
                serde_json::to_vec(&case["request"]).unwrap(),
                "{name}"
            );
            sent.push(name.as_str());
        }
        let reply = serde_json::to_vec(&case["reply"]).unwrap();
        let served = &case["reply"]["result"];
        match hire_reply(Ok(reply)).unwrap() {
            Hired::Started { agent } => assert_eq!(agent, served["agent_id"], "{name}"),
            Hired::Refused { code, detail } => {
                assert_eq!(detail.as_deref(), served["detail"].as_str(), "{name}");
                codes.push(code);
            }
            other => panic!("{name}: {other:?}"),
        }
    }
    sent.sort();
    assert_eq!(sent, ["dependency", "private-digest-wrong-name"]);
    codes.sort();
    assert_eq!(
        codes,
        [
            "hire_local_persona_ambiguous",
            "hire_persona_changed",
            "persona_dependency_missing",
            "private_persona_missing",
            "private_persona_missing",
        ]
    );
}

/// A card whose lists can't be read isn't read as a hire card: its approval
/// couldn't carry the picks Prefrontal requires.
#[test]
fn a_card_whose_lists_cannot_be_read_is_no_hire_card() {
    let mut reply = case("catalog-card-with-picks")["reply"].clone();
    reply["result"][0]["hireDecision"]["picks"]["sections"][0]["min"] = json!("one");
    let (rows, _) = asks::pending(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert_eq!(rows[0].ask.hire, None);
    // A persona in a shape this app doesn't know is the same.
    let mut reply = case("catalog-card-with-picks")["reply"].clone();
    reply["result"][0]["hireDecision"]["persona"] = json!(["@cortexkit/hire-persona"]);
    let (rows, _) = asks::pending(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert_eq!(rows[0].ask.hire, None);
}

//! Automations' own samples of how it words a flow, and what an update of
//! one may do. The review shows its words exactly as they come and reads no
//! meaning from them, so a sentence worded anew must neither be dropped nor
//! reworded here. What may grow comes apart from the words, and each kind of
//! growth has a sentence of this app's.

use super::*;
use crate::times::trigger_words;

const SAMPLES: [&str; 17] = [
    fixture!("catalog-flow-growth-text-v1/with-text.json"),
    fixture!("catalog-flow-growth-text-v1/without-text.json"),
    fixture!("catalog-flow-view-v2.5/added-provider-need.json"),
    fixture!("catalog-flow-view-v2.5/added-two-keyed-flows.json"),
    fixture!("catalog-flow-view-v2.5/cto-added.json"),
    fixture!("catalog-flow-view-v2.5/cto-added-legacy.json"),
    fixture!("catalog-flow-view-v2.5/present-and-added.json"),
    fixture!("catalog-flow-view-v2.5/update-changed.json"),
    fixture!("catalog-flow-update-access-v1.1/clearing.json"),
    fixture!("catalog-flow-update-access-v1.1/facts-claims.json"),
    fixture!("catalog-flow-update-access-v1.1/ops.json"),
    fixture!("catalog-flow-update-access-v1.1/roots.json"),
    fixture!("catalog-flow-update-access-v1.1/sinks.json"),
    fixture!("catalog-flow-update-access-v1.1/spend-events-templates.json"),
    fixture!("catalog-flow-update-access-v1.1/web-keys.json"),
    fixture!("catalog-flow-template-text-v1-pretag2/growth-text-only.json"),
    fixture!("catalog-flow-template-text-v1-pretag2/with-template-text.json"),
];

/// The recorded update review with Automations' words and its comparison of
/// access put in the place of the recorded flow's.
fn reworded(flow: &Value, access: Option<&Value>) -> Reviewed {
    changed("states.json", "prepare-update", |r| {
        with_flow_comparison(r);
        let shown = &mut r["sections"][0]["facts"][0]["flow"];
        for member in [
            "title",
            "purpose",
            "explanation",
            "runs",
            "can_read",
            "can_change",
            "extra",
            "warnings",
        ] {
            shown[member] = flow[member].clone();
        }
        if let Some(access) = access {
            shown["update"]["access"] = access.clone();
        }
    })
}

#[test]
fn every_worded_line_is_shown_as_automations_wrote_it() {
    let (mut flows, mut grown) = (0, 0);
    for sample in SAMPLES {
        let sample: Value = serde_json::from_str(sample).unwrap();
        for row in sample["flows"].as_array().unwrap() {
            flows += 1;
            let (name, flow) = (row["name"].as_str().unwrap(), &row["flow"]);
            let access = sample["card_facts"][name].get("update");
            let reviewed = reworded(flow, access);
            let assessment = reviewed.assessment();
            let card = assessment.cards().next().unwrap();
            assert_eq!(flow["runs"], json!(card.runs), "{name}");
            assert_eq!(trigger_words(&card.runs, "UTC"), card.runs, "{name}");
            assert_eq!(flow["can_read"], json!(card.can_read), "{name}");
            assert_eq!(flow["can_change"], json!(card.can_change), "{name}");
            assert_eq!(flow["warnings"], json!(card.warnings), "{name}");
            // A disclosure this app doesn't know by its label holds the
            // review back instead of being left out in silence.
            let known = flow["extra"].as_array().unwrap().len() == card.details.len();
            assert!(known || applies(&reviewed) == 0, "{name}");

            let Some(growth) = access.and_then(|access| access["growth"].as_array()) else {
                continue;
            };
            if growth.is_empty() {
                assert!(!matches!(card.access, Some(Access::Wider(_))), "{name}");
                continue;
            }
            let Some(Access::Wider(lines)) = &card.access else {
                panic!("{name}: {:?}", card.access);
            };
            grown += growth.len();
            assert_eq!(lines.len(), growth.len(), "{name}: {lines:?}");
            let unknown = lines
                .iter()
                .any(|line| line.words.contains("can’t describe"));
            assert!(!unknown, "{name}: {lines:?}");
        }
    }
    assert!(flows >= SAMPLES.len() && grown > 25, "{flows} {grown}");
}

/// A new operation is said in its own service's words, with its exact name
/// beside them. Without such words it is said in this app's.
#[test]
fn a_new_operation_is_said_in_its_own_services_words() {
    let lines = |sample: &str| {
        let sample: Value = serde_json::from_str(sample).unwrap();
        let row = &sample["flows"][0];
        let access = &sample["card_facts"][row["name"].as_str().unwrap()]["update"];
        let reviewed = reworded(&row["flow"], Some(access));
        let assessment = reviewed.assessment();
        match &assessment.cards().next().unwrap().access {
            Some(Access::Wider(lines)) => lines
                .iter()
                .map(|line| (line.words.clone(), line.exact.clone()))
                .collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        }
    };
    let with = lines(SAMPLES[0]);
    assert_eq!(
        with[0],
        (
            "New: Example Forge: Read issues and comments on Example Forge.".to_owned(),
            Some("example-forge.issues.read".to_owned())
        )
    );
    assert!(with[1].0.ends_with("iss\u{2026}"), "{:?}", with[1]);
    let without = lines(SAMPLES[1]);
    assert_eq!(with[2], without[2]);
    for (words, exact) in without {
        assert!(words.starts_with("Can use a new operation of example-forge."));
        assert_eq!(exact, None);
    }
}

/// A template can come to allow more copies or wider settings. The sentence
/// says which, and without one this app says only that the template changed.
#[test]
fn a_changed_template_is_said_in_automations_words() {
    let lines = |sample: &str, name: &str| {
        let sample: Value = serde_json::from_str(sample).unwrap();
        let rows = sample["flows"].as_array().unwrap();
        let row = rows.iter().find(|row| row["name"] == name).unwrap();
        let reviewed = reworded(&row["flow"], Some(&sample["card_facts"][name]["update"]));
        let assessment = reviewed.assessment();
        match &assessment.cards().next().unwrap().access {
            Some(Access::Wider(lines)) => {
                assert!(lines.iter().all(|line| line.exact.is_none()));
                lines.iter().map(|line| line.words.clone()).collect()
            }
            _ => Vec::new(),
        }
    };
    let (plain, worded) = (SAMPLES[15], SAMPLES[16]);
    assert_eq!(
        lines(worded, "@example/both-limits"),
        [
            "The setting \"Count\" allows more than before.",
            "A Fonso can have up to 5 copies, before 2."
        ]
    );
    assert_eq!(
        lines(plain, "@example/both-limits"),
        [
            "The template settings changed.",
            "The automation template changed."
        ]
    );
    for sample in [plain, worded] {
        assert!(lines(sample, "@example/longer-running").is_empty());
    }
}

/// Agents and Projects passes the sentence on to an app that says it reads it,
/// in a review with the very same digest as without it.
#[test]
fn a_whole_review_carries_the_sentence_for_an_app_that_reads_it() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-review-v2/flow-growth-text.json")).unwrap();
    let row = |case: &str| rows.iter().find(|row| row["case"] == case).unwrap();
    let opening = Opening {
        route: ROUTE.into(),
        operation: Operation::Update,
        package: "@example/flow-watch".into(),
        version: "2.0.0".into(),
        id: OPENING,
    };
    let asked = crate::wire::projects::review::accepting_growth_text(opening.prepare(None));
    let with = row("prepare-with-growth-text");
    assert_eq!(body(&asked), with["request_bytes"].as_str().unwrap());

    let shown = |case: &str| {
        let reply = serde_json::from_str(row(case)["reply_bytes"].as_str().unwrap()).unwrap();
        let review = decoded(&reply);
        let digest = review.review_digest.clone();
        let reviewed = Reviewed::new(opening.clone(), &here(), review);
        let assessment = reviewed.assessment();
        let card = assessment.cards().next().unwrap();
        let Some(Access::Wider(lines)) = &card.access else {
            panic!("{case}: {:?}", card.access);
        };
        assert_eq!(lines.len(), 1, "{case}: {lines:?}");
        (digest, lines[0].words.clone(), lines[0].exact.clone())
    };
    let (digest, words, exact) = shown("prepare-with-growth-text");
    assert_eq!(words, "New: Calendar: List calendar events.");
    assert_eq!(exact.as_deref(), Some("calendar.list"));
    let without = shown("get-without-growth-text");
    assert_eq!(without.0, digest);
    assert!(
        without.1.starts_with("Can use a new operation of"),
        "{}",
        without.1
    );
}

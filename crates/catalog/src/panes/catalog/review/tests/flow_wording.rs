//! Automations' own samples of how it words a flow, and what an update of
//! one may do. The review shows its words exactly as they come and reads no
//! meaning from them, so a sentence worded anew must neither be dropped nor
//! reworded here. What may grow comes apart from the words, and each kind of
//! growth has a sentence of this app's.

use super::*;
use crate::times::trigger_words;

const SAMPLES: [&str; 13] = [
    fixture!("catalog-flow-view-v2.5/added-provider-need.json"),
    fixture!("catalog-flow-view-v2.5/added-two-keyed-flows.json"),
    fixture!("catalog-flow-view-v2.5/cto-added.json"),
    fixture!("catalog-flow-view-v2.5/cto-added-legacy.json"),
    fixture!("catalog-flow-view-v2.5/present-and-added.json"),
    fixture!("catalog-flow-view-v2.5/update-changed.json"),
    fixture!("catalog-flow-update-access-v1/clearing.json"),
    fixture!("catalog-flow-update-access-v1/facts-claims.json"),
    fixture!("catalog-flow-update-access-v1/ops.json"),
    fixture!("catalog-flow-update-access-v1/roots.json"),
    fixture!("catalog-flow-update-access-v1/sinks.json"),
    fixture!("catalog-flow-update-access-v1/spend-events-templates.json"),
    fixture!("catalog-flow-update-access-v1/web-keys.json"),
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
            let Some(Access::Wider(words)) = &card.access else {
                panic!("{name}: {:?}", card.access);
            };
            grown += growth.len();
            assert_eq!(words.lines().count(), growth.len(), "{name}: {words}");
            assert!(!words.contains("can’t describe"), "{name}: {words}");
        }
    }
    assert!(flows >= SAMPLES.len() && grown > 25, "{flows} {grown}");
}

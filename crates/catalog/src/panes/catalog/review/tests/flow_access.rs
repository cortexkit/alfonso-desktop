//! Each flow in the change needs its own comparison. A complete report for
//! the first one cannot make the rest safe to approve.

use super::*;

const FILE: &str = "states.json";
const CASE: &str = "prepare-update";

#[test]
fn a_report_cannot_replace_the_flow_comparison() {
    let review = changed(FILE, CASE, |r| {
        r["sources"] = json!([]);
        r["sections"] = json!([{"module_id":"basal","label":"Flows","text":"No new permissions.",
            "packages":[{"package":"@example/flow-board-tidy","version":"2.0.0"}]}]);
    });
    assert_eq!(
        review.assessment().blockers,
        [Blocker::Uncovered {
            package: "@example/flow-board-tidy".into(),
            version: "2.0.0".into()
        }]
    );
    assert_eq!(applies(&review), 0);
}

#[test]
fn all_flow_comparisons_must_clear_both_checks() {
    for edited in [0, 1] {
        for state in [
            "verified",
            "missing",
            "wider",
            "reset",
            "both",
            "no archive",
            "wrong module",
        ] {
            let reviewed = changed(FILE, CASE, |r| {
                with_flow_comparison(r);
                let name = "@example/flow-second";
                let mut package = r["packages"][0].clone();
                package["name"] = json!(name);
                package["parents"] = json!(["@example/flow-board-tidy"]);
                r["packages"].as_array_mut().unwrap().push(package);
                let mut pair = r["update"]["rows"][0].clone();
                pair["package"] = json!(name);
                r["update"]["rows"].as_array_mut().unwrap().push(pair);
                let mut script = r["sources"][0].clone();
                script["package"] = json!(name);
                script["source_ref"] = json!("<source-2>");
                r["sources"].as_array_mut().unwrap().push(script);
                let facts = &mut r["sections"][0]["facts"];
                let mut second = facts[0].clone();
                second["package"] = json!(name);
                second["flow"]["source"]["source_ref"] = json!("<source-2>");
                facts.as_array_mut().unwrap().push(second);
                let update = &mut facts[edited]["flow"]["update"];
                update["changes"] = json!("A revised schedule.");
                update["rows"] = json!([{"label":"Script","before":null,"after":"New version.","change":"changed"}]);
                if matches!(state, "wider" | "both") {
                    update["access"]["wider"] = json!(true);
                    update["access"]["growth"] = json!([{"kind":"facts_text","item":"text"}]);
                }
                if matches!(state, "reset" | "both") {
                    update["access"]["clears_values"] = json!(true);
                }
                match state {
                    "missing" => {
                        update.as_object_mut().unwrap().remove("access");
                    }
                    "no archive" => {
                        r["update"]["rows"].as_array_mut().unwrap().remove(edited);
                    }
                    "wrong module" => r["sections"][0]["module_id"] = json!("other"),
                    _ => (),
                }
            });
            let assessment = reviewed.assessment();
            assert_eq!(assessment.cards().count(), 2);
            assert_eq!(
                applies(&reviewed),
                usize::from(state == "verified"),
                "{edited} {state} {:?}",
                assessment.blockers
            );
            let card = assessment.cards().nth(edited).unwrap();
            assert_eq!(
                assessment
                    .blockers
                    .contains(&Blocker::ClearsValues(card.package.clone())),
                matches!(state, "reset" | "both")
            );
            assert_eq!(
                assessment
                    .blockers
                    .contains(&Blocker::WiderAccess(card.package.clone())),
                matches!(state, "wider" | "both")
            );
            if matches!(state, "wider" | "both") {
                assert_eq!(
                    card.access,
                    Some(Access::Wider("Can read the private text of facts.".into()))
                );
            }
        }
    }
}

#[test]
fn malformed_or_conflicting_access_is_never_an_empty_comparison() {
    for invalid in [
        Value::Null,
        json!({"growth":[],"wider":false}),
        json!({"wider":false,"clears_values":false}),
        json!({"growth":[],"clears_values":false}),
        json!({"wider":false,"clears_values":false,"growth":[],"unknown":1}),
        json!({"growth":[{"kind":"op_added","item":""}],"wider":true,"clears_values":false}),
        json!({"growth":[{"kind":"\u{200b}","item":"x"}],"wider":true,"clears_values":false}),
        json!({"growth":[],"wider":true,"clears_values":false}),
        json!({"growth":[{"kind":"facts_text","item":"text"}],"wider":false,"clears_values":false}),
    ] {
        let mut sample = answer(FILE, CASE);
        sample["result"]["sections"][0]["facts"][0]["flow"]["update"]["access"] = invalid;
        for op in [Op::CatalogReviewPrepare, Op::CatalogReviewGet] {
            assert!(!matches!(
                review_reply(op, Ok(serde_json::to_vec(&sample).unwrap())),
                Reply::Read(_)
            ));
        }
    }
}

#[test]
fn growth_is_ordered_and_never_displays_raw_key_targets_or_claims() {
    let reviewed = changed(FILE, CASE, |r| {
        r["sections"][0]["facts"][0]["flow"]["update"]["access"] = json!({"wider":true,"clears_values":false,"growth":[
            {"kind":"claims_added","item":r#"{"agent":"$self","source_kind":"task"}"#},
            {"kind":"digest_louder","item":"piggyback"},
            {"kind":"secret_added","item":"private target"},
            {"kind":"web_method_added","item":"example.com POST"},
            {"kind":"web_method_added","item":"example.com POST"},
            {"kind":"future_kind","item":"unknown target"}
        ]});
    });
    assert_eq!(applies(&reviewed), 0);
    let blocks = present::blocks(&reviewed, Operation::Update, Noun::Flow);
    let permissions = blocks
        .iter()
        .find_map(|block| match block {
            present::Block::Flow(view) => view.facts.iter().find(|f| f.label == "Permissions"),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        permissions.words.lines().collect::<Vec<_>>(),
        [
            "Requests a claim for task for the Fonso running this flow. Agent Coordination does not act on this claim.",
            "Can include a summary with another message without waking the Fonso.",
            "Can use an additional key.",
            "Can now use POST on example.com",
            "This flow requests additional access that Alfonso can’t describe.",
        ]
    );
}

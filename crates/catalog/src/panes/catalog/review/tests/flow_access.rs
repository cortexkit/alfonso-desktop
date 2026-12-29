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
            assert!(
                !assessment
                    .blockers
                    .contains(&Blocker::WiderAccess(card.package.clone()))
            );
            assert_eq!(
                assessment
                    .new_access
                    .iter()
                    .map(|one| &one.package)
                    .collect::<Vec<_>>(),
                if matches!(state, "wider" | "both") {
                    vec![&card.package]
                } else {
                    Vec::new()
                }
            );
            if matches!(state, "wider" | "both") {
                assert_eq!(
                    card.access,
                    Some(Access::Wider(vec![said(
                        "Can read the private text of facts."
                    )]))
                );
            }
        }
    }
}

/// More access that the review says in full is the person's to allow, one tick
/// for each flow, and only in the review that said it.
#[test]
fn new_access_is_approved_only_with_its_own_tick() {
    let mut reviewed = changed(FILE, CASE, |r| {
        with_flow_comparison(r);
        let update = &mut r["sections"][0]["facts"][0]["flow"]["update"];
        update["rows"] = json!([
            {"label":"Can call","change":"added","before":null,"after":"Service Connections: github read"},
            {"label":"Runs","change":"changed","before":"Every hour","after":"Every five minutes"},
            {"label":"Script","before":null,"after":"New version.","change":"changed"}
        ]);
        update["access"] = json!({"wider":true,"clears_values":false,
            "growth":[{"kind":"op_added","item":"plexus.github_read"}]});
    });
    assert_eq!(reviewed.assessment().blockers, []);
    let access = reviewed.assessment().new_access.clone();
    let [access] = access.as_slice() else {
        panic!("one flow gets more access")
    };
    assert_eq!(
        access.lines,
        [said(
            "Can use a new operation of Service Connections: github read"
        )]
    );
    assert_eq!(applies(&reviewed), 0);
    assert!(!reviewed.toggle_access("@example/another"));
    assert!(reviewed.toggle_access(&access.package));
    assert_eq!(applies(&reviewed), 1);
    assert!(reviewed.toggle_access(&access.package));
    assert_eq!(applies(&reviewed), 0);

    let blocks = present::blocks(&reviewed, Operation::Update, Noun::Flow);
    let at = |found: fn(&present::Block<'_>) -> bool| blocks.iter().position(found);
    let ask = at(|block| matches!(block, present::Block::NewAccess(_))).unwrap();
    assert!(ask < at(|block| matches!(block, present::Block::Flow(_))).unwrap());
    // The only warning left says that somebody else publishes the flow.
    let warned: Vec<_> = blocks
        .iter()
        .filter_map(|block| match block {
            present::Block::Callout(callout) => Some(callout.label.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(warned, [NOT_OURS]);
    let changes = blocks.iter().find_map(|block| match block {
        present::Block::Flow(view) => view.facts.iter().find(|f| f.label == "What changes"),
        _ => None,
    });
    assert_eq!(
        changes.unwrap().words,
        "Can call, new: Service Connections: github read\nRuns: Every five minutes. Before: Every hour"
    );
}

/// A persona that brings such a flow, as the service answered: the one thing to
/// allow is named, and nothing else holds the update.
#[test]
fn a_personas_update_asks_for_what_its_flow_gets() {
    let reply: Value =
        serde_json::from_slice(fixture!("persona-update-more-access-1225/review.json").as_bytes())
            .unwrap();
    let opening = Opening {
        route: ROUTE.into(),
        operation: Operation::Update,
        package: "@cortexkit/persona-swe-head".into(),
        version: "1.2.5".into(),
        id: OPENING,
    };
    let mut reviewed = Reviewed::new(opening, &here(), decoded(&reply));
    assert_eq!(reviewed.assessment().blockers, []);
    let flow = "@cortexkit/flow-github-repo-events";
    let asked = &reviewed.assessment().new_access;
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (asked[0].package.as_str(), asked[0].title.as_str()),
        (flow, "GitHub activity")
    );
    assert_eq!(
        asked[0].lines,
        [said(
            "Can use a new operation of Service Connections: github read"
        )]
    );
    assert_eq!(applies(&reviewed), 0);
    assert!(reviewed.toggle_access(flow));
    assert_eq!(applies(&reviewed), 1);
}

/// Installing a persona can move an automation it shares with another one to a
/// newer version. The review then names what the older version's users get, as
/// an update's does.
#[test]
fn an_install_that_moves_a_shared_flow_asks_for_what_that_flow_gets() {
    const LIFTED: &str = "lifted-dependency.json";
    const INSTALL: &str = "review-prepare-add-lifted-dependency";
    let flow = "@cortexkit/flow-remind-at";
    let mut review = reviewed(LIFTED, INSTALL);
    assert_eq!(review.assessment().blockers, []);
    let lines: Vec<_> = review
        .assessment()
        .packages
        .iter()
        .map(|line| (line.name.as_str(), line.change.clone()))
        .collect();
    assert_eq!(
        lines,
        [
            (
                flow,
                Some(FleetChange::Updated {
                    from: "1.0.0".into()
                })
            ),
            ("@example/persona-swe-head", Some(FleetChange::Added)),
        ]
    );
    let asked = &review.assessment().new_access;
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].package, flow);
    assert_eq!(applies(&review), 0);
    assert!(review.toggle_access(flow));
    assert_eq!(applies(&review), 1);

    // A hire's review of the same install says the same. Only Agent
    // Coordination asks for it, and its reply names the Fonso besides.
    let mut hire = answer(LIFTED, "hire-prepare-lifted-dependency");
    hire["result"].as_object_mut().unwrap().remove("agent_id");
    let hire = decoded(&hire);
    let install = decoded(&answer(LIFTED, INSTALL));
    assert_eq!(hire.packages, install.packages);
    assert_eq!(hire.update, install.update);

    // Without the comparison the move stays closed, as an update's does.
    let review = changed(LIFTED, INSTALL, |r| {
        r.as_object_mut().unwrap().remove("update");
    });
    assert_eq!(
        review.assessment().blockers,
        [
            Blocker::AccessUnchecked("@example/persona-swe-head".into()),
            Blocker::Archives(flow.into()),
        ]
    );
    assert_eq!(applies(&review), 0);
}

/// Where Automations sends the service's own sentence with an operation, that
/// one stands, with the operation's exact name. Words that hide something
/// aren't shown.
#[test]
fn an_operations_own_sentence_stands_with_its_exact_name() {
    let text = "Service Connections: Read issues and test results on GitHub.";
    let growth = |kind: &str, text: &str| {
        let reviewed = changed(FILE, CASE, |r| {
            with_flow_comparison(r);
            r["sections"][0]["facts"][0]["flow"]["update"]["access"] = json!({
                "wider": true, "clears_values": false,
                "growth": [{"kind": kind, "item": "plexus.github_read", "text": text}]
            });
        });
        reviewed.assessment().new_access[0].lines.clone()
    };
    for (kind, before) in [
        ("op_added", "New: "),
        ("op_mutate", "Can now change data with this: "),
        (
            "op_model_spend",
            "Can spend money on model calls with this: ",
        ),
        ("delegate_added", "Can do this on behalf of another Fonso: "),
    ] {
        assert_eq!(
            growth(kind, text),
            [AccessLine {
                words: format!("{before}{text}"),
                exact: Some("plexus.github_read".into()),
            }]
        );
    }
    assert_eq!(
        growth("op_added", "Read\u{202e} nothing"),
        [said(
            "Can use a new operation of Service Connections: github read"
        )]
    );
}

fn said(words: &str) -> AccessLine {
    AccessLine {
        words: words.into(),
        exact: None,
    }
}

/// Every row that Automations has recorded reads, whatever its label.
#[test]
fn recorded_comparisons_of_what_a_flow_may_do_are_whole() {
    for name in [
        "ops",
        "roots",
        "sinks",
        "web-keys",
        "spend-events-templates",
    ] {
        let file = format!(
            "{}/../../fixtures/catalog-flow-update-access-v1.1/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let reply: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let mut found = Vec::new();
        rows_of(&reply, &mut found);
        assert!(!found.is_empty(), "{name}");
        for rows in found {
            let reviewed = changed(FILE, CASE, |r| {
                with_flow_comparison(r);
                r["sections"][0]["facts"][0]["flow"]["update"]["rows"] = rows.clone();
            });
            assert_eq!(reviewed.assessment().blockers, [], "{name}: {rows}");
        }
    }
    for row in [
        json!({"label":"Can read","change":"added","before":null,"after":"x","also":1}),
        json!({"label":"Can read","change":"added","before":"y","after":"x"}),
        json!({"label":"Can read","change":"moved","before":"y","after":"x"}),
        json!({"label":"\u{200b}","change":"added","before":null,"after":"x"}),
        json!({"label":"Can read","change":"added","before":null,"after":"x\u{202e}y"}),
        json!({"label":"Can read","change":"added","before":null,"after":{"x":1}}),
    ] {
        let reviewed = changed(FILE, CASE, |r| {
            with_flow_comparison(r);
            r["sections"][0]["facts"][0]["flow"]["update"]["rows"] = json!([row]);
        });
        assert!(
            matches!(
                reviewed.assessment().blockers[..],
                [Blocker::AccessUnchecked(_)]
            ),
            "{row}"
        );
    }
}

fn rows_of(value: &Value, found: &mut Vec<Value>) {
    match value {
        Value::Object(members) => {
            if members.contains_key("from_version")
                && let Some(rows) = members.get("rows")
            {
                found.push(rows.clone());
            }
            members.values().for_each(|value| rows_of(value, found));
        }
        Value::Array(values) => values.iter().for_each(|value| rows_of(value, found)),
        _ => {}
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
            {"kind":"break_through","item":"$self"},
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
            "Requests a claim for task for the Fonso running this automation. Agent Coordination does not act on this claim.",
            "Can include a summary with another message without waking the Fonso.",
            "Can wake the Fonso running this automation during quiet hours.",
            "Can use an additional key.",
            "Can now use POST on example.com",
            "This automation requests additional access that Alfonso can’t describe.",
        ]
    );
}

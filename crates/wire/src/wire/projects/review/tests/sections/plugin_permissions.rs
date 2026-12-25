use serde_json::json;

use super::plugin_fixture_reads::{ACCEPTED, example};
use super::*;

fn raw_fact(sample: &str) -> Value {
    let reply: Value = serde_json::from_str(sample).unwrap();
    reply["result"]["facts"][0].clone()
}

fn read_fact(raw: &Value) -> Fact {
    serde_json::from_value(raw.clone()).unwrap()
}

fn assert_scopes(actual: Option<&[Scope]>, raw: Option<&Value>, case: &str) {
    let Some(actual) = actual else {
        assert!(raw.is_none(), "{case}: scope list was dropped");
        return;
    };
    let actual: Vec<_> = actual
        .iter()
        .map(|entry| json!({"scope": entry.scope, "label": entry.label}))
        .collect();
    assert_eq!(actual, *raw.unwrap().as_array().unwrap(), "{case}");
}

#[test]
fn plugin_fixtures_keep_exact_permissions_counts_and_needs() {
    for (name, sample, _) in ACCEPTED {
        let reply: Value = serde_json::from_str(sample).unwrap();
        for raw in reply["result"]["facts"].as_array().unwrap() {
            let fact = read_fact(raw);
            let plugin = connector(&fact);
            let server = &raw["connector"];
            if let Some(actual) = &plugin.connector {
                assert_eq!(actual.name, server["name"], "{name}");
                assert_eq!(actual.url, server["url"], "{name}");
                assert_eq!(actual.reads, server["reads"].as_u64(), "{name}");
                assert_eq!(actual.writes, server["writes"].as_u64(), "{name}");
                let expected_tools = match server["tools"].as_str().unwrap() {
                    "reviewed" => Tools::Reviewed,
                    "from_server" => Tools::FromServer,
                    other => panic!("{name}: {other}"),
                };
                assert_eq!(actual.tools, expected_tools, "{name}");
                assert_scopes(actual.scopes.as_deref(), server.get("scopes"), name);
            } else {
                assert!(server.is_null(), "{name}: connector was dropped");
            }
            let raw_needs = raw["needs"].as_array().unwrap();
            assert_eq!(plugin.needs.len(), raw_needs.len(), "{name}");
            for (need, raw) in plugin.needs.iter().zip(raw_needs) {
                assert_eq!(need.provider, raw["provider"], "{name}");
                assert_eq!(need.resource.as_deref(), raw["resource"].as_str(), "{name}");
            }
            let update = &raw["update"];
            if let Some(actual) = &plugin.update {
                assert_eq!(actual.from_version, update["from_version"], "{name}");
                assert_eq!(
                    Some(actual.keeps_access),
                    update["keeps_access"].as_bool(),
                    "{name}"
                );
                assert_eq!(
                    actual.rows.len(),
                    update["rows"].as_array().unwrap().len(),
                    "{name}"
                );
                assert!(
                    actual
                        .rows
                        .iter()
                        .all(|row| !matches!(row, AccessRow::Unrecognized(_))),
                    "{name}"
                );
                assert_scopes(
                    actual.added_scopes.as_deref(),
                    update.get("added_scopes"),
                    name,
                );
                assert_scopes(
                    actual.removed_scopes.as_deref(),
                    update.get("removed_scopes"),
                    name,
                );
            } else {
                assert!(update.is_null(), "{name}: update was dropped");
            }
        }
    }
}

#[test]
fn plugin_removed_rows_and_url_change_keep_exact_identities() {
    let rows = |sample| {
        connector(&read_fact(&raw_fact(sample)))
            .update
            .as_ref()
            .unwrap()
            .rows
            .clone()
    };
    assert_eq!(
        rows(example!("scopes-connector-dropped")),
        [
            AccessRow::RemovedConnector {
                before: PreviousConnector {
                    name: "Google Mail".into(),
                    url: "https://gmailmcp.googleapis.com/mcp".into(),
                    tools: Tools::FromServer,
                    reads: None,
                    writes: None,
                }
            },
            AccessRow::RemovedSignIn {
                before: FactNeed {
                    provider: "google-workspace".into(),
                    resource: None,
                }
            },
        ]
    );
    assert_eq!(
        rows(example!("update-keeps-access")),
        [AccessRow::RemovedAction {
            id: "update_issue_status".into(),
            before: ActionAccess {
                risk: ActionRisk::Write,
                ask_first: false,
                targets: vec![],
                title: None,
                email_send: false,
                unavailable: false,
                returns_credentials: false,
                limited_inputs: false,
            },
        }]
    );
    assert_eq!(
        rows(example!("update-url")),
        [AccessRow::Listed(AccessChange {
            label: "url".into(),
            before: "https://mcp.linear.app/mcp".into(),
            after: "https://New.example.com/Team/mcp".into(),
            change: "changed".into(),
        })]
    );
}

#[test]
fn plugin_action_updates_keep_both_sides_in_service_order() {
    let update = |sample| {
        connector(&read_fact(&raw_fact(sample)))
            .update
            .clone()
            .unwrap()
    };
    let all = update(example!("update-action-rows"));
    let narrower = update(example!("update-action-rows-keeps-access"));
    let removed = AccessRow::RemovedAction {
        id: "get_issue".into(),
        before: ActionAccess {
            risk: ActionRisk::Read,
            ask_first: false,
            targets: vec![],
            title: Some("Read an issue".into()),
            email_send: false,
            unavailable: false,
            returns_credentials: false,
            limited_inputs: false,
        },
    };
    assert!(narrower.keeps_access);
    assert_eq!(narrower.rows.as_slice(), std::slice::from_ref(&removed));
    assert!(!all.keeps_access);
    assert_eq!(
        all.rows,
        [
            removed,
            AccessRow::ChangedAction {
                id: "search_issues".into(),
                also_changed: vec![],
                before: ActionAccess {
                    risk: ActionRisk::Read,
                    ask_first: false,
                    targets: vec![],
                    title: None,
                    email_send: false,
                    unavailable: false,
                    returns_credentials: false,
                    limited_inputs: false,
                },
                after: ActionAccess {
                    risk: ActionRisk::Write,
                    ask_first: true,
                    targets: vec![ActionTarget::WebHost],
                    title: Some("Send issue searches".into()),
                    email_send: false,
                    unavailable: false,
                    returns_credentials: false,
                    limited_inputs: false,
                },
            },
            AccessRow::AddedAction {
                id: "send_email".into(),
                after: ActionAccess {
                    risk: ActionRisk::Destructive,
                    ask_first: true,
                    targets: vec![ActionTarget::Email],
                    title: Some("Send mail".into()),
                    email_send: false,
                    unavailable: false,
                    returns_credentials: false,
                    limited_inputs: false,
                },
            },
        ]
    );
    for i in [0, 1, 2] {
        let mut raw = raw_fact(example!("update-action-rows"));
        let rows = raw["update"]["rows"].as_array_mut().unwrap();
        rows.push(rows[i].clone());
        assert!(serde_json::from_value::<Fact>(raw).is_err());
    }
}

#[test]
fn plugin_new_or_changed_actions_cannot_claim_to_keep_access() {
    let action = json!({"risk": "read", "ask_first": true, "targets": []});
    for row in [
        json!({"label": "action", "change": "added", "after": action}),
        json!({"label": "action", "change": "changed", "before": action, "after": action}),
    ] {
        let mut raw = raw_fact(example!("update-keeps-access"));
        raw["update"]["rows"] = json!([row]);
        assert!(serde_json::from_value::<Fact>(raw).is_err());
    }
    let mut raw = raw_fact(example!("update-action-rows-keeps-access"));
    raw["update"]["keeps_access"] = json!(false);
    assert!(
        !connector(&read_fact(&raw))
            .update
            .as_ref()
            .unwrap()
            .keeps_access
    );
}

#[test]
fn plugin_scope_lists_are_bounded_distinct_and_exact() {
    let mut raw = raw_fact(example!("scopes-first-install"));
    for (case, scopes) in [
        ("null list", Value::Null),
        ("not a list", json!({"scope": "a", "label": null})),
        ("empty list", json!([])),
        ("empty scope", json!([{"scope": "", "label": null}])),
        ("missing label", json!([{"scope": "a"}])),
        ("numeric label", json!([{"scope": "a", "label": 1}])),
        ("positional entry", json!([["a", null]])),
        (
            "unknown entry member",
            json!([{"scope": "a", "label": null, "provider": "slack"}]),
        ),
        (
            "repeated scope",
            json!([{"scope": "a", "label": null}, {"scope": "a", "label": "Other"}]),
        ),
        (
            "65 scopes",
            json!(
                (0..65)
                    .map(|i| json!({"scope": i.to_string(), "label": null}))
                    .collect::<Vec<_>>()
            ),
        ),
    ] {
        raw["connector"]["scopes"] = scopes;
        assert!(
            serde_json::from_value::<Fact>(raw.clone()).is_err(),
            "{case}"
        );
    }

    let mut exact: Vec<_> = (0..61)
        .map(|i| json!({"scope": i.to_string(), "label": null}))
        .collect();
    exact.extend([
        json!({"scope": "A", "label": ""}),
        json!({"scope": "a", "label": " A \t"}),
        json!({"scope": "  Scope ".repeat(120), "label": "  Words ".repeat(120)}),
    ]);
    raw["connector"]["scopes"] = json!(exact);
    let fact = read_fact(&raw);
    let actual = connector(&fact).connector.as_ref().unwrap();
    assert_scopes(
        actual.scopes.as_deref(),
        raw["connector"].get("scopes"),
        "64 scopes",
    );
}

#[test]
fn plugin_scope_deltas_must_be_paired_and_agree_with_current_permissions() {
    let raw = raw_fact(example!("scopes-widened"));
    let update = &raw["update"];
    let added = &update["added_scopes"][0];
    let removed = json!({"scope": "old", "label": null});
    for (case, additions, removals) in [
        ("only added", Some(json!([added])), None),
        ("only removed", None, Some(json!([removed]))),
        ("null added", Some(Value::Null), Some(json!([removed]))),
        ("null removed", Some(json!([added])), Some(Value::Null)),
        ("both empty", Some(json!([])), Some(json!([]))),
        ("added twice", Some(json!([added, added])), Some(json!([]))),
        (
            "removed twice",
            Some(json!([])),
            Some(json!([removed, removed])),
        ),
        (
            "added and removed",
            Some(json!([added])),
            Some(json!([added])),
        ),
        (
            "added isn't current",
            Some(json!([removed])),
            Some(json!([])),
        ),
        (
            "added label differs",
            Some(json!([{"scope": added["scope"], "label": null}])),
            Some(json!([])),
        ),
        (
            "still current with another label",
            Some(json!([])),
            Some(json!([{"scope": added["scope"], "label": null}])),
        ),
    ] {
        let mut copy = raw.clone();
        let fields = copy["update"].as_object_mut().unwrap();
        for (key, value) in [("added_scopes", additions), ("removed_scopes", removals)] {
            if let Some(value) = value {
                fields.insert(key.into(), value);
            } else {
                fields.remove(key);
            }
        }
        assert!(serde_json::from_value::<Fact>(copy).is_err(), "{case}");
    }

    let mut raw = raw;
    raw["update"]["removed_scopes"] = json!([removed]);
    let fact = read_fact(&raw);
    let actual = connector(&fact).update.as_ref().unwrap();
    assert_scopes(
        actual.added_scopes.as_deref(),
        raw["update"].get("added_scopes"),
        "same update adds a scope",
    );
    assert_scopes(
        actual.removed_scopes.as_deref(),
        raw["update"].get("removed_scopes"),
        "same update removes a scope",
    );
}

#[test]
fn plugin_unrecorded_access_rows_stay_whole_and_unrecognized() {
    let mut raw = raw_fact(example!("update-keeps-access"));
    let action = json!({"risk": "read", "ask_first": true, "targets": []});
    let server = json!({"name": "A", "url": "https://A.example/mcp", "tools": "from_server"});
    let need = json!({"provider": "mcp"});
    let mut rows = vec![
        // Where the tools come from must really move, between the two
        // sources the recordings show, with exactly both sides.
        json!({"label": "tools", "change": "changed", "before": "reviewed", "after": "reviewed"}),
        json!({"label": "tools", "change": "changed", "before": "reviewed", "after": "unfamiliar"}),
        json!({"label": "tools", "change": "changed", "before": "reviewed", "after": "from_server", "extra": true}),
        json!({"label": "tools", "change": "added", "after": "from_server"}),
        json!({"label": "url", "change": "changed", "before": "https://one.example", "after": null}),
        json!({"label": "url", "change": "removed", "before": "https://one.example"}),
        json!({"label": "connector", "change": "added", "after": server, "before": null}),
        json!({"label": "connector", "change": "added", "after": ["A", "https://A.example/mcp", "from_server"]}),
        json!({"label": "connector", "change": "added", "after": {"name": "A", "url": "https://A.example/mcp", "tools": "from_server", "reads": 0}}),
        json!({"label": "connector", "change": "added", "after": {"name": "A", "url": "https://A.example/mcp", "tools": "from_server", "owner": "B"}}),
        json!({"label": "connector", "change": "removed", "before": server, "after": null}),
        json!({"label": "sign_in", "change": "added", "after": need, "extra": true}),
        json!({"label": "sign_in", "change": "added", "after": {"provider": "mcp", "region": "eu"}}),
        json!({"label": "sign_in", "change": "added", "after": ["mcp"]}),
        json!({"label": "sign_in", "change": "changed", "before": need, "after": {"provider": "slack"}, "extra": true}),
        json!({"label": "sign_in", "change": "changed", "before": ["mcp"], "after": {"provider": "slack"}}),
        json!({"label": "sign_in", "change": "changed", "before": need}),
        json!({"label": "action", "change": "added", "before": null, "after": action}),
        json!({"label": "action", "change": "added", "after": action, "extra": true}),
        json!({"label": "action", "change": "added", "after": ["read", true, []]}),
        json!({"label": "action", "change": "changed", "before": action, "after": null}),
        json!({"label": "action", "change": "changed", "before": action, "after": action, "extra": true}),
        json!({"label": "action", "change": "removed", "after": action}),
        json!({"label": "action", "change": "removed", "before": action, "after": null}),
        json!({"label": "action", "change": "removed", "before": action, "extra": true}),
        json!({"label": "action", "change": "removed", "before": ["read", true, []]}),
        json!({"label": "action", "change": "removed", "before": {"risk": "unknown", "ask_first": true, "targets": []}}),
        json!({"label": "action", "change": "removed", "before": {"risk": "read", "ask_first": 0, "targets": []}}),
        json!({"label": "action", "change": "removed", "before": {"risk": "read", "ask_first": true, "targets": ["file"]}}),
        json!({"label": "action", "change": "removed", "before": {"risk": "read", "ask_first": true, "targets": [], "title": null}}),
        json!({"label": "connector", "change": "removed", "before": {"name": "A", "url": "https://A.example/mcp", "tools": "reviewed", "reads": 0}}),
        json!({"label": "connector", "change": "removed", "before": {"name": "A", "url": "https://A.example/mcp", "tools": "from_server", "writes": 0}}),
        json!({"label": "connector", "change": "removed", "before": {"name": "A", "url": "https://A.example/mcp", "tools": "unfamiliar"}}),
        json!({"label": "connector", "change": "removed", "before": {"name": "A", "url": "https://A.example/mcp", "tools": "from_server", "scopes": []}}),
        json!({"grants": ["admin"]}),
        Value::Null,
    ];
    for label in ["url", "tools", "connector", "sign_in", ""] {
        rows.push(json!({"label": label, "change": "removed", "before": action}));
        rows.push(json!({"label": label, "change": "added", "after": action}));
        rows.push(json!({"label": label, "change": "changed", "before": action, "after": action}));
    }
    raw["update"]["rows"] = json!(rows);
    let fact = read_fact(&raw);
    let actual = &connector(&fact).update.as_ref().unwrap().rows;
    let expected: Vec<_> = rows
        .into_iter()
        .map(|row| AccessRow::Unrecognized(Unrecorded(row)))
        .collect();
    assert_eq!(actual, &expected);
}

#[test]
fn plugin_removed_rows_can_keep_recorded_optional_members_and_counts() {
    let mut raw = raw_fact(example!("scopes-connector-dropped"));
    let rows = &mut raw["update"]["rows"];
    rows[0]["before"]["tools"] = json!("reviewed");
    rows[0]["before"]["reads"] = json!(0);
    rows[0]["before"]["writes"] = json!(2);
    rows[1]["before"] =
        json!({"provider": "mcp", "resource": "https://Mcp.example.com/Team-A/mcp"});
    rows.as_array_mut().unwrap().push(json!({
        "label": " Delete_Things ", "change": "removed",
        "before": {"risk": "destructive", "ask_first": true, "targets": ["web.host", "email"], "title": "Delete things"}
    }));
    let fact = read_fact(&raw);
    let actual = &connector(&fact).update.as_ref().unwrap().rows;
    let [
        AccessRow::RemovedConnector { before: server },
        AccessRow::RemovedSignIn { before: need },
        AccessRow::RemovedAction { id, before: action },
    ] = &actual[..]
    else {
        panic!("expected three typed rows, got {actual:?}");
    };
    assert_eq!(
        (server.tools.clone(), server.reads, server.writes),
        (Tools::Reviewed, Some(0), Some(2))
    );
    assert_eq!(need.provider, "mcp");
    assert_eq!(
        need.resource.as_deref(),
        Some("https://Mcp.example.com/Team-A/mcp")
    );
    assert_eq!(id, " Delete_Things ");
    assert_eq!(action.risk, ActionRisk::Destructive);
    assert!(action.ask_first);
    assert_eq!(action.targets, [ActionTarget::WebHost, ActionTarget::Email]);
    assert_eq!(action.title.as_deref(), Some("Delete things"));
}

#[test]
fn plugin_removed_rows_cannot_claim_current_or_repeated_removals() {
    let raw = raw_fact(example!("scopes-connector-dropped"));
    let mut still_present = raw.clone();
    still_present["connector"] = raw["update"]["rows"][0]["before"].clone();
    assert!(serde_json::from_value::<Fact>(still_present).is_err());

    let mut still_needed = raw.clone();
    still_needed["needs"] = json!([raw["update"]["rows"][1]["before"]]);
    assert!(serde_json::from_value::<Fact>(still_needed).is_err());

    for (sample, i) in [
        (raw.clone(), 0),
        (raw, 1),
        (raw_fact(example!("update-keeps-access")), 0),
    ] {
        let mut repeated = sample;
        let rows = repeated["update"]["rows"].as_array_mut().unwrap();
        rows.push(rows[i].clone());
        assert!(serde_json::from_value::<Fact>(repeated).is_err());
    }
}

#[test]
fn plugin_v2_5_update_rows_read_as_their_own_rows() {
    let rows = |sample| {
        connector(&read_fact(&raw_fact(sample)))
            .update
            .as_ref()
            .unwrap()
            .rows
            .clone()
    };
    let linear = FactNeed {
        provider: "linear".into(),
        resource: None,
    };
    let bound = FactNeed {
        provider: "mcp".into(),
        resource: Some("https://mcp.linear.app/mcp".into()),
    };
    assert_eq!(
        rows(example!("update-sign-in-changed")),
        [AccessRow::ChangedSignIn {
            before: linear.clone(),
            after: bound.clone(),
        }]
    );
    assert_eq!(
        rows(example!("update-sign-in-added")),
        [AccessRow::AddedSignIn {
            after: linear.clone()
        }]
    );
    assert_eq!(
        rows(example!("update-connector-added")),
        [
            AccessRow::AddedConnector {
                after: Connector {
                    name: "Linear".into(),
                    url: "https://mcp.linear.app/mcp".into(),
                    tools: Tools::FromServer,
                    reads: None,
                    writes: None,
                    scopes: None,
                },
            },
            AccessRow::AddedSignIn { after: bound },
        ]
    );
    let tools = rows(example!("update-tools-changed"));
    assert_eq!(
        tools[0],
        AccessRow::ChangedTools {
            before: Tools::Reviewed,
            after: Tools::FromServer,
        }
    );
    let removed: Vec<&str> = tools[1..]
        .iter()
        .map(|row| match row {
            AccessRow::RemovedAction { id, .. } => id.as_str(),
            other => panic!("expected a removed action, got {other:?}"),
        })
        .collect();
    assert_eq!(
        removed,
        [
            "comment_issue",
            "create_issue",
            "get_issue",
            "search_issues",
            "update_issue_status"
        ]
    );
}

/// An added or replaced sign-in, or an added connection, says what the new
/// version has: a row that contradicts the fact it sits in, or repeats
/// another, makes the fact unreadable, as a removed row that does so does.
#[test]
fn plugin_added_and_changed_rows_must_agree_with_the_new_version() {
    let changed = raw_fact(example!("update-sign-in-changed"));
    let added = raw_fact(example!("update-sign-in-added"));
    let connected = raw_fact(example!("update-connector-added"));
    let tools = raw_fact(example!("update-tools-changed"));
    let mut cases: Vec<(&str, Value)> = Vec::new();

    let mut case = added.clone();
    case["needs"] = json!([]);
    cases.push(("an added sign-in the new version doesn't need", case));

    let mut case = changed.clone();
    case["needs"] = json!([{"provider": "linear"}, changed["needs"][0]]);
    cases.push(("a replaced sign-in still needed", case));

    let mut case = changed.clone();
    case["needs"] = json!([]);
    cases.push(("a replacing sign-in the new version doesn't need", case));

    let mut case = changed.clone();
    case["update"]["rows"][0]["before"] = changed["update"]["rows"][0]["after"].clone();
    read_fact(&case);
    let mut repeated = case.clone();
    repeated["update"]["rows"]
        .as_array_mut()
        .unwrap()
        .push(case["update"]["rows"][0].clone());
    cases.push(("a repeated sign-in method change", repeated));
    case["needs"] = json!([]);
    cases.push(("a method change for an absent sign-in", case));

    let mut case = connected.clone();
    case["connector"] = Value::Null;
    case["needs"] = json!([]);
    case["update"]["rows"] = json!([connected["update"]["rows"][0]]);
    cases.push(("an added connection the new version doesn't have", case));

    for (name, sample, i) in [
        ("an added sign-in", &added, 0),
        ("a replaced sign-in", &changed, 0),
        ("an added connection", &connected, 0),
        ("a tools change", &tools, 0),
    ] {
        let mut case = sample.clone();
        let rows = case["update"]["rows"].as_array_mut().unwrap();
        rows.push(rows[i].clone());
        cases.push((name, case));
    }

    for (case, raw) in cases {
        assert!(serde_json::from_value::<Fact>(raw).is_err(), "{case}");
    }
}

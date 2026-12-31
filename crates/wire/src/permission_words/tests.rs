use super::*;

use chrono::{FixedOffset, Utc};
use serde_json::{Value, json};

fn served_case(name: &str) -> Value {
    let suite: Value = serde_json::from_str(fixture!("grant-card-v2.3/cases.json")).unwrap();
    suite["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == name)
        .unwrap()
        .clone()
}

fn served_get(name: &str) -> Value {
    served_case(name)["get"]["reply"]["result"].take()
}

fn fact(fact: &Fact) -> (&'static str, &str) {
    (fact.label, fact.value.as_ref())
}

#[test]
fn automation_reviews_name_the_allowed_methods_without_inventing_any_for_site_logins() {
    let book: Value = serde_json::from_str(fixture!("grant-card-secrets-v1.2/cases.json")).unwrap();
    let mut checked = std::collections::BTreeSet::new();
    let mut hidden = Vec::new();
    for case in book["cases"].as_array().unwrap() {
        let name = case["case"].as_str().unwrap();
        let route = case["approver"].as_str().unwrap();
        let expected = match name {
            "flow-api-key" | "version-upgrade" => Some("GET · POST"),
            "flow-site-login" => None,
            _ => continue,
        };
        let outer = &case["get"]["reply"]["result"];
        let review = GrantReview::decode(outer).unwrap();
        let view = project(Some(&review), &Utc).unwrap();
        assert_eq!(view.rows.len(), 1);
        assert_eq!(
            view.title,
            if name == "flow-site-login" {
                "Sign in to accounts.example.com with the saved login \u{201c}site-password\u{201d}?"
            } else {
                "Allow this access?"
            }
        );
        let row = &view.rows[0];
        let flow = &outer["grant"]["card"]["rows"][0]["holder"]["flow"];
        assert_eq!(row.automation[0].label, "Version");
        assert_eq!(
            row.automation[0].value,
            format!("{} · install-A", flow["version"])
        );
        assert_eq!(
            fact(&row.automation[1]),
            ("Runs on", flow["computer"]["name"].as_str().unwrap())
        );
        assert_eq!(
            fact(row.applies_on.as_ref().unwrap()),
            ("Applies on", "Unknown computer ‹10000000›")
        );
        assert_eq!(
            row.resource.as_ref().unwrap().value,
            outer["grant"]["card"]["rows"][0]["subject"]["destination_line"]
                .as_str()
                .unwrap()
        );
        let methods: Vec<_> = row
            .facts()
            .filter(|(f, _)| f.label == "Methods")
            .map(|(f, _)| f.value.as_ref())
            .collect();
        if methods.as_slice() != expected.as_slice() {
            hidden.push((name, route));
        }
        assert!(!review.in_answer_scope());
        assert!(checked.insert((name, route)));
    }
    assert_eq!(checked.len(), 9);
    assert_eq!(hidden, Vec::new(), "methods missing or incorrect in review");
}

#[test]
fn the_five_record_example_keeps_the_credential_method_and_separate_computers() {
    let book: Value = serde_json::from_str(fixture!("grant-card-batch-v1.1/cases.json")).unwrap();
    let outer = &book["approved"]["get"]["reply"]["result"];
    let records = outer["grant"]["records"].as_array().unwrap();
    assert_eq!(records.len(), 5);
    // Exercise individual checked rows, not a batch answer or a signature.
    for (i, record) in records.iter().enumerate() {
        let mut single = outer.clone();
        single["grant"] = record.clone();
        let review = GrantReview::decode(&single).unwrap_or_else(|e| panic!("record {i}: {e:?}"));
        assert!(review.in_answer_scope());
        let view = project(Some(&review), &Utc).unwrap();
        assert_eq!(view.rows.len(), 1);
        let row = &view.rows[0];
        let methods: Vec<_> = row
            .facts()
            .filter(|(one, _)| one.label == "Methods")
            .map(|(one, _)| one.value.as_ref())
            .collect();
        match i {
            0 | 1 => {
                assert!(row.automation.is_empty());
                assert!(methods.is_empty());
                assert!(row.applies_on.is_none());
                continue;
            }
            2 => assert_eq!(methods, ["GET · POST"]),
            3 => assert!(methods.is_empty()),
            4 => {
                assert_eq!(methods, ["GET"]);
                assert_eq!(row.subject_kind, SubjectKind::Credential);
                assert_eq!(
                    row.resource.as_ref().unwrap().value,
                    "Sent only to api.appstoreconnect.apple.com/v1"
                );
                assert_eq!(
                    row.heading,
                    "daily-fetch · credential:tokenkey:appstoreconnect"
                );
            }
            _ => unreachable!(),
        }
        assert_eq!(fact(&row.automation[0]), ("Version", "7 · install-A"));
        assert_eq!(
            fact(&row.automation[1]),
            (
                "Runs on",
                if i == 3 {
                    "Unknown computer ‹20000000›"
                } else {
                    "Unknown computer ‹10000000›"
                }
            )
        );
        assert_eq!(
            row.applies_on.as_ref().unwrap().value,
            if i == 3 {
                "Unknown computer ‹20000000›"
            } else {
                "Unknown computer ‹10000000›"
            }
        );
    }
}

#[test]
fn secret_headings_distinguish_worker_coverage_on_every_route() {
    let book: Value = serde_json::from_str(fixture!("grant-card-secrets-v1.2/cases.json")).unwrap();
    let mut checked = std::collections::BTreeSet::new();
    for case in book["cases"].as_array().unwrap() {
        let suffix = match case["case"].as_str().unwrap() {
            "agent-secret-head-only" => " only",
            "agent-secret-with-workers" => " and its workers",
            _ => continue,
        };
        let outer = &case["get"]["reply"]["result"];
        let review = GrantReview::decode(outer).unwrap();
        let view = project(Some(&review), &Utc).unwrap();
        assert_eq!(view.rows.len(), 1);
        let facts = &outer["grant"]["card"]["rows"][0];
        let shown = &view.rows[0];
        assert_eq!(
            shown.heading,
            format!("{}{suffix}", facts["holder"]["name"].as_str().unwrap())
        );
        assert!(
            shown
                .resource
                .as_ref()
                .unwrap()
                .value
                .contains(facts["subject"]["name"].as_str().unwrap())
        );
        assert!(
            shown
                .resource
                .as_ref()
                .unwrap()
                .value
                .contains(facts["subject"]["destination_line"].as_str().unwrap())
        );
        assert!(!review.in_answer_scope());
        assert!(checked.insert((suffix, case["approver"].as_str().unwrap())));
    }
    assert_eq!(checked.len(), 6);
}

#[test]
fn the_computer_count_and_read_only_status_are_independent() {
    assert_eq!(APPROVAL, "Approval");
    assert_eq!(computers_caption(1), "On 1 computer");
    assert_eq!(computers_caption(2), "On 2 computers");
    assert_eq!(
        unavailable_status(false),
        "Alfonso can’t check this request right now. Open it again in a moment, or answer it on your phone."
    );
    assert_eq!(unavailable_status(true), "This request has expired.");
}

#[test]
fn keep_existing_lists_all_37_permissions_in_recorded_order() {
    let served = served_get("keep-existing-37-rows");
    let review = GrantReview::decode(&served).unwrap();
    let view = project(Some(&review), &Utc).unwrap();
    assert_eq!(view.title, "Keep what your bots can do today?");
    assert_eq!(
        view.intro,
        "These permissions move together. Check what each Fonso can do before you approve."
    );
    assert_eq!(view.service_name, "Credential Vault");
    assert_eq!(view.grant_label, "Keep all 37 permissions");
    assert_eq!(view.caption, "37 permissions · Until you revoke them");

    let expected = served["grant"]["card"]["rows"].as_array().unwrap();
    assert_eq!(expected.len(), 37);
    assert_eq!(view.rows.len(), 37);
    for (row, recorded) in view.rows.iter().zip(expected) {
        let holder = recorded["holder"]["name"].as_str().unwrap();
        let subject = recorded["subject"]["name"].as_str().unwrap();
        assert_eq!(row.heading, format!("{holder} · {subject}"));
        assert_eq!(row.holder_kind, HolderKind::Agent);
        assert_eq!(row.subject_kind, SubjectKind::Bot);
        assert_eq!(row.holder_note, None);
        assert_eq!(
            fact(row.resource.as_ref().unwrap()),
            (
                "Repository",
                recorded["resource"]["label"].as_str().unwrap()
            )
        );
        assert_eq!(
            row.action_groups.as_ref().map(fact),
            Some(("Action groups", "Read · Change · Send"))
        );
        assert!(row.actions.is_empty());
        assert!(row.duration.is_none());
    }
}

#[test]
fn mixed_card_shows_actions_after_groups_and_keeps_actions_only_row() {
    let review = GrantReview::decode(&served_get("use-mixed")).unwrap();
    let view = project(Some(&review), &Utc).unwrap();
    assert_eq!(view.title, "Allow this access?");
    assert_eq!(view.intro, "Service Connections");
    assert_eq!(view.grant_label, "Allow");
    assert_eq!(view.caption, "2 permissions · Until you revoke them");
    assert_eq!(view.rows.len(), 2);
    for (row, repository, groups) in [
        (
            &view.rows[0],
            "example-org/repo-00",
            Some(("Action groups", "Read · Change · Send")),
        ),
        (&view.rows[1], "example-org/repo-01", None),
    ] {
        assert_eq!(row.heading, "agent-example · github_app:20418");
        assert_eq!(
            fact(row.resource.as_ref().unwrap()),
            ("Repository", repository)
        );
        assert_eq!(row.action_groups.as_ref().map(fact), groups);
        assert_eq!(
            row.actions.iter().map(fact).collect::<Vec<_>>(),
            [("Can read", "List checks on a commit")]
        );
        assert!(row.duration.is_none());
    }
    let checked = &review.records()[0].card().rows[0];
    assert_eq!(
        checked
            .groups
            .iter()
            .map(|g| (g.effect, g.label.as_str()))
            .collect::<Vec<_>>(),
        [
            (Effect::Change, "Change"),
            (Effect::Read, "Read"),
            (Effect::Send, "Send")
        ]
    );
}

#[test]
fn single_repository_puts_duration_on_the_row_without_empty_action_headings() {
    let review = GrantReview::decode(&served_get("use-one-repository")).unwrap();
    let view = project(Some(&review), &Utc).unwrap();
    assert_eq!(view.title, "Allow this access?");
    assert_eq!(view.intro, "Credential Vault");
    assert_eq!(view.grant_label, "Allow");
    assert_eq!(view.caption, "Permission");
    let [row] = &view.rows[..] else {
        panic!("expected one repository")
    };
    assert_eq!(row.heading, "agent-example · github_app:20418");
    assert_eq!(
        fact(row.resource.as_ref().unwrap()),
        ("Repository", "example-org/repo-00")
    );
    assert_eq!(
        row.action_groups.as_ref().map(fact),
        Some(("Action groups", "Read · Change · Send"))
    );
    assert!(row.actions.is_empty());
    assert_eq!(
        row.duration.as_ref().map(fact),
        Some(("Duration", "Until you revoke it"))
    );
}

#[test]
fn actions_only_v1_shows_the_whole_subject_without_an_action_groups_line() {
    let case = served_case("keep-existing-37-rows");
    let cards: Vec<_> = case["old_watch"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item.get("card"))
        .collect();
    let [card] = &cards[..] else {
        panic!("expected one older action-only card")
    };
    let review = GrantReview::decode(card).unwrap();
    let view = project(Some(&review), &Utc).unwrap();
    assert_eq!(view.title, "Allow this access?");
    assert_eq!(view.intro, "Service Connections");
    assert_eq!(view.grant_label, "Allow");
    assert_eq!(view.caption, "Permission");
    let [row] = &view.rows[..] else {
        panic!("expected one notes permission")
    };
    assert_eq!(row.heading, "agent-example · connection:notes");
    assert_eq!(row.subject_kind, SubjectKind::Connection);
    assert_eq!(row.subject_icon(), SubjectIcon::Plug);
    assert_eq!(
        fact(row.resource.as_ref().unwrap()),
        ("Scope", "Whole subject")
    );
    assert!(row.action_groups.is_none());
    assert_eq!(
        row.actions.iter().map(fact).collect::<Vec<_>>(),
        [("Can read", "List notes")]
    );
    assert_eq!(
        row.duration.as_ref().map(fact),
        Some(("Duration", "Until you revoke it"))
    );
    let details = view.details();
    assert_eq!(details.row_count(), 1);
    let row = details.row(0).unwrap();
    assert_eq!(row.resource_label, "Whole subject");
    assert_eq!(
        row.row_key,
        "agent:agent-example|connection:connection:notes|*"
    );
    assert_eq!(
        row.entries().map(|entry| entry.id).collect::<Vec<_>>(),
        ["notes.list"]
    );
}

fn synthetic_review(
    name: &str,
    edit: impl FnOnce(&mut Value, &mut Value),
) -> std::sync::Arc<GrantReview> {
    edit_review(name, |payload, card, _| edit(payload, card))
}

fn edit_review(
    name: &str,
    edit: impl FnOnce(&mut Value, &mut Value, &mut Value),
) -> std::sync::Arc<GrantReview> {
    let mut outer = served_get(name);
    crate::grant_review::edit_fixture(&mut outer, edit);
    GrantReview::decode(&outer).unwrap()
}

#[test]
fn action_prefix_counts_keep_duplicates_and_preserve_order_within_each_effect() {
    let review = synthetic_review("use-one-repository", |payload, card| {
        let row = &mut payload["rows"][0];
        let groups = row["groups"].as_array_mut().unwrap();
        let extra = json!({
            "id": "github.group.read.more", "digest": "1".repeat(64),
            "label": "More reading", "effect": "read"
        });
        groups.insert(2, extra);
        let actions = [
            ("example.a", "read", "Read"),
            ("example.b", "send", "Send"),
            ("example.c", "read", "Read"),
            ("example.d", "change", "Change"),
            ("example.e", "read", "List files"),
        ];
        let digest = "2".repeat(64);
        row["actions"] = json!(actions.map(|(id, effect, label)| json!({
            "id": id, "effect": effect, "label": label, "definition_digest": digest
        })));
        card["expert"]["rows"][0]["actions"] = json!(actions.map(|(id, _, _)| json!({
            "id": id, "definition_digest": digest
        })));
        let groups = card["expert"]["rows"][0]["groups"].as_array_mut().unwrap();
        groups.insert(
            2,
            json!({"id": "github.group.read.more", "digest": "1".repeat(64)}),
        );
        let row = &mut card["rows"][0];
        row["groups"]
            .as_array_mut()
            .unwrap()
            .insert(2, json!({"label": "More reading", "effect": "read"}));
        row["reads"] = json!(["Read", "More reading", "Read", "Read", "List files"]);
        row["changes"] = json!(["Change", "Change"]);
        row["sends"] = json!(["Send", "Send"]);
    });
    let view = project(Some(&review), &Utc).unwrap();
    let [row] = &view.rows[..] else {
        panic!("expected one mixed permission")
    };
    assert_eq!(
        row.action_groups.as_ref().map(fact),
        Some(("Action groups", "Read · More reading · Change · Send"))
    );
    assert_eq!(
        row.actions.iter().map(fact).collect::<Vec<_>>(),
        [
            ("Can read", "Read · Read · List files"),
            ("Can change", "Change"),
            ("Can send", "Send")
        ],
        "actions with the same label as a group or each other must remain visible"
    );
}

#[test]
fn other_decisions_keep_their_renderer_titles_and_only_keeping_uses_the_intro() {
    for (decision, title) in [
        ("install", "Install this?"),
        ("install_and_use", "Install and allow this access?"),
        ("keep_existing", "Keep what your bots can do today?"),
    ] {
        let review = synthetic_review("use-one-repository", |payload, card| {
            payload["decision"] = json!(decision);
            card["decision"] = json!(decision);
            card["title"] = json!(title);
        });
        let view = project(Some(&review), &Utc).unwrap();
        assert_eq!(view.title, title);
        assert_eq!(view.rows.len(), 1);
        if decision == "keep_existing" {
            assert_eq!(view.grant_label, "Keep this permission");
            assert_eq!(view.intro, "Check this permission before you approve.");
        } else {
            assert_eq!(view.grant_label, "Allow");
            assert_eq!(view.intro, "Credential Vault");
        }
    }
}

#[test]
fn finite_duration_uses_local_permission_expiry_once_even_with_other_deadlines() {
    let zone = FixedOffset::east_opt(3_600).unwrap();
    let expiry = 1_800_003_600_000_i64;
    let single = synthetic_review("refresh-within-delivery", |payload, card| {
        payload["expires_at_ms"] = json!(expiry);
        card["expires_at_ms"] = json!(expiry);
    });
    assert_eq!(single.expires_at_ms(), 1_800_000_301_000);
    assert_eq!(single.deliver_until_ms(), 1_800_000_600_000);
    let view = project(Some(&single), &zone).unwrap();
    assert_eq!(view.caption, "Permission");
    assert_eq!(view.rows.len(), 1);
    assert_eq!(
        view.rows[0].duration.as_ref().map(fact),
        Some(("Duration", "Until 15 January 2027 at 10:00"))
    );

    let several = synthetic_review("use-mixed", |payload, card| {
        payload["expires_at_ms"] = json!(expiry + 42_000);
        card["expires_at_ms"] = json!(expiry + 42_000);
    });
    let view = project(Some(&several), &zone).unwrap();
    assert_eq!(
        view.caption,
        "2 permissions · Until 15 January 2027 at 10:00:42"
    );
    assert_eq!(view.rows.len(), 2);
    assert!(view.rows.iter().all(|row| row.duration.is_none()));
}

#[test]
fn computer_holder_uses_the_fixed_name_and_one_note_on_its_row() {
    let review = synthetic_review("use-one-repository", |payload, card| {
        payload["rows"][0]["holder"] = json!({"kind": "computer"});
        let key = "computer|bot:github_app:20418|repository:github:example-org/repo-00";
        card["expert"]["rows"][0]["row_key"] = json!(key);
        card["rows"][0]["row_key"] = json!(key);
        card["rows"][0]["holder"] = json!({
            "id": "computer", "name": "This computer", "name_source": "fixed"
        });
    });
    let view = project(Some(&review), &Utc).unwrap();
    let [row] = &view.rows[..] else {
        panic!("expected one computer permission")
    };
    assert_eq!(row.holder_kind, HolderKind::Computer);
    assert_eq!(row.heading, "This computer · github_app:20418");
    assert_eq!(
        row.holder_note,
        Some("This applies on each computer listed below.")
    );
}

#[test]
fn unrepresentable_permission_expiry_refuses_the_whole_projection() {
    for expiry in [
        DateTime::<Utc>::MAX_UTC.timestamp_millis(),
        9_007_199_254_740_991,
    ] {
        let review = synthetic_review("use-one-repository", |payload, card| {
            payload["expires_at_ms"] = json!(expiry);
            card["expires_at_ms"] = json!(expiry);
        });
        let zone = FixedOffset::east_opt(3_600).unwrap();
        assert_unreviewable(Some(&review), &zone);
    }
}

fn assert_unreviewable(review: Option<&GrantReview>, zone: &impl TimeZone) {
    let Err(refusal) = project(review, zone) else {
        panic!("a request without all displayable facts must not show any permission rows");
    };
    assert_eq!(refusal.title, "This permission can’t be verified");
    assert_eq!(
        refusal.body,
        "This app can’t read every action in the request."
    );
}

#[test]
fn unavailable_reviews_share_one_title_and_body() {
    assert_unreviewable(None, &Utc);
    let mut served = served_get("use-one-repository");
    served["grant"]["payload_b64url"] = json!("not the payload");
    let refused = GrantReview::decode(&served);
    assert!(refused.is_err());
    assert_unreviewable(refused.ok().as_deref(), &Utc);
}

#[test]
fn unrepresentable_delivery_deadline_refuses_the_whole_projection() {
    let review = edit_review("use-mixed", |_, _, record| {
        let delivery = DateTime::<Utc>::MAX_UTC.timestamp_millis();
        record["deliver_until_ms"] = json!(delivery);
        record["issued_at_ms"] = json!(delivery - 600_000);
    });
    assert_unreviewable(Some(&review), &FixedOffset::east_opt(3_600).unwrap());
}

#[test]
fn delivery_note_uses_the_record_deadline_not_the_card_answer_expiry() {
    let zone = FixedOffset::east_opt(3_600).unwrap();
    let review = GrantReview::decode(&served_get("refresh-within-delivery")).unwrap();
    let view = project(Some(&review), &zone).unwrap();
    assert_eq!(
        view.delivery_note,
        "Each computer must receive this approval by 15 January 2027 at 09:10."
    );
    assert_eq!(view.answer_expires_at_ms(), 1_800_000_301_000);

    let review = edit_review("refresh-within-delivery", |_, _, record| {
        record["deliver_until_ms"] = json!(1_800_000_642_000_i64);
    });
    let view = project(Some(&review), &zone).unwrap();
    assert_eq!(
        view.delivery_note,
        "Each computer must receive this approval by 15 January 2027 at 09:10:42."
    );
    assert_eq!(view.answer_expires_at_ms(), 1_800_000_301_000);
}

#[test]
fn details_keep_every_recorded_row_group_and_action_in_expert_order() {
    for (name, count, entry_count, issuer_line, issuer) in [
        (
            "keep-existing-37-rows",
            37,
            111,
            "Issued by Credential Vault",
            "claustrum",
        ),
        ("use-mixed", 2, 5, "Issued by Service Connections", "plexus"),
        (
            "use-one-repository",
            1,
            3,
            "Issued by Credential Vault",
            "claustrum",
        ),
    ] {
        let served = served_get(name);
        let review = GrantReview::decode(&served).unwrap();
        let view = project(Some(&review), &Utc).unwrap();
        let details = view.details();
        assert_eq!(details.issued_by, issuer_line);
        assert_eq!(details.issuer_description, issuer);
        let card = &served["grant"]["card"];
        let expert = &card["expert"];
        assert_eq!(details.grant_ids, [expert["grant_id"].as_str().unwrap()]);
        assert!(details.replaces.is_none());
        assert_eq!(details.row_count(), count);
        assert_eq!(expert["rows"].as_array().unwrap().len(), count);
        assert!(details.row(count).is_none());
        let mut total = 0;
        for (i, expected) in expert["rows"].as_array().unwrap().iter().enumerate() {
            let row = details.row(i).unwrap();
            assert_eq!(
                row.resource_label,
                card["rows"][i]["resource"]["label"].as_str().unwrap()
            );
            assert_eq!(row.row_key, expected["row_key"].as_str().unwrap());
            let groups = expected["groups"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|g| (g, "digest"));
            let actions = expected["actions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| (a, "definition_digest"));
            let expected: Vec<_> = groups
                .chain(actions)
                .map(|(entry, key)| DetailEntry {
                    id: entry["id"].as_str().unwrap(),
                    digest: entry[key].as_str().unwrap(),
                    group_note: None,
                })
                .collect();
            let entries: Vec<_> = row.entries().collect();
            assert_eq!(entries, expected);
            total += entries.len();
        }
        assert_eq!(total, entry_count);
    }
}

#[test]
fn details_show_all_replaced_ids_and_explain_nonstandard_group_labels() {
    let replaced = ["1".repeat(32), "f".repeat(32)];
    let review = synthetic_review("use-one-repository", |payload, card| {
        payload["replaces"] = json!(replaced);
        card["replaces"] = json!(replaced);
        for (i, label, list) in [
            (0, "Read", "changes"),
            (1, "rEaD", "reads"),
            (2, "Send messages", "sends"),
        ] {
            payload["rows"][0]["groups"][i]["label"] = json!(label);
            card["rows"][0]["groups"][i]["label"] = json!(label);
            card["rows"][0][list][0] = json!(label);
        }
    });
    let view = project(Some(&review), &Utc).unwrap();
    let details = view.details();
    let replaces = details.replaces.as_ref().unwrap();
    assert_eq!(replaces.label, "Replaces");
    assert_eq!(replaces.ids, &replaced);
    let row = details.row(0).unwrap();
    assert_eq!(
        row.entries()
            .map(|entry| entry.group_note)
            .collect::<Vec<_>>(),
        [
            Some(GroupNote {
                label: "Read",
                effect: "Change"
            }),
            None,
            Some(GroupNote {
                label: "Send messages",
                effect: "Send"
            }),
        ]
    );
}

#[test]
fn computer_labels_use_exact_renderer_names_and_disambiguating_prefixes() {
    let review = GrantReview::decode(&served_get("use-mixed")).unwrap();
    let view = project(Some(&review), &Utc).unwrap();
    assert_eq!(
        view.computers().collect::<Vec<_>>(),
        ["Unknown computer ‹10000000›", "Unknown computer ‹20000000›"]
    );
    let ids = [
        "deadbeef100000000000000000000000",
        "deadbeef200000000000000000000000",
    ];
    for (first, second, source, clash, expected) in [
        (
            "Studio <Desk>",
            "Studio <Desk>",
            "paired",
            true,
            ["Studio <Desk> · deadbeef1", "Studio <Desk> · deadbeef2"],
        ),
        (
            "Studio <Desk>",
            "Other Desk",
            "paired",
            false,
            ["Studio <Desk>", "Other Desk"],
        ),
        (
            "Unknown computer ‹deadbeef2›",
            "Unknown computer ‹deadbeef2›",
            "unknown",
            true,
            [
                "Unknown computer ‹deadbeef2› · deadbeef1",
                "Unknown computer ‹deadbeef2›",
            ],
        ),
    ] {
        let review = edit_review("use-one-repository", |payload, card, record| {
            payload["computers"] = json!(ids);
            record["computers"] = json!(ids);
            card["computers"] = json!([
                {"machine_id": ids[0], "short_id": "deadbeef1", "name": first, "name_source": "fleet", "clash": clash},
                {"machine_id": ids[1], "short_id": "deadbeef2", "name": second, "name_source": source, "clash": clash}
            ]);
        });
        let view = project(Some(&review), &Utc).unwrap();
        assert_eq!(view.computers().collect::<Vec<_>>(), expected);
        assert_eq!(view.this_computer_index(ids[1]), Some(1));
        for name in [second, "deadbeef2", "This computer", ""] {
            assert_eq!(view.this_computer_index(name), None);
        }
    }
}

#[test]
fn typed_resources_and_subjects_choose_labels_and_decorative_icons() {
    for (subject, id, icon, resource, key, label) in [
        (
            "bot",
            "github_app:20418",
            SubjectIcon::Github,
            "repository",
            "github:owner/repo",
            "Repository",
        ),
        (
            "connection",
            "connection:test",
            SubjectIcon::Plug,
            "account",
            "example",
            "Account",
        ),
        (
            "package",
            "package:test",
            SubjectIcon::Blocks,
            "mail_domain",
            "example",
            "Mail domain",
        ),
        (
            "ability",
            "ability:test",
            SubjectIcon::Shield,
            "host",
            "example",
            "Host",
        ),
        (
            "credential",
            "credential:test",
            SubjectIcon::KeyRound,
            "folder",
            "example",
            "Folder",
        ),
        (
            "credential",
            "category:test",
            SubjectIcon::KeyRound,
            "target",
            "example",
            "Target",
        ),
    ] {
        let review = synthetic_review("use-one-repository", |payload, card| {
            payload["rows"][0]["subject"] = json!({"kind": subject, "id": id});
            payload["rows"][0]["resource"] =
                json!({"kind": resource, "key": key, "label": "<Scope & name>"});
            card["rows"][0]["subject"] =
                json!({"id": id, "name": "Subject <Name>", "name_source": "catalog"});
            card["rows"][0]["resource"] = json!({"key": key, "label": "<Scope & name>"});
            let row_key = format!("agent:agent-example|{subject}:{id}|{resource}:{key}");
            card["rows"][0]["row_key"] = json!(row_key);
            card["expert"]["rows"][0]["row_key"] = json!(row_key);
        });
        let view = project(Some(&review), &Utc).unwrap();
        let row = &view.rows[0];
        assert_eq!(row.subject_icon(), icon);
        assert_eq!(row.heading, "agent-example · Subject <Name>");
        assert_eq!(
            fact(row.resource.as_ref().unwrap()),
            (label, "<Scope & name>")
        );
        assert_eq!(
            view.details().row(0).unwrap().resource_label,
            "<Scope & name>"
        );
    }
}

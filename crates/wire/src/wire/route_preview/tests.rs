use super::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn sample(name: &str) -> Vec<u8> {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/route-settings-v1.3");
    std::fs::read(dir.join(name)).unwrap()
}

#[test]
fn routing_settings_are_the_published_recordings() {
    let manifest = String::from_utf8(sample("SHA256SUMS")).unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(&manifest)),
        "f9ce70dc01f4c3e7be96ad9b087176cc781a2b2674b29e1a27a3edfc042e1e87"
    );
    assert_eq!(manifest.lines().count(), 10);
    for line in manifest.lines() {
        let (digest, name) = line.split_once("  ").unwrap();
        assert_eq!(hex::encode(Sha256::digest(sample(name))), digest, "{name}");
    }
}

#[test]
fn check_a_task_uses_the_providers_list_including_tasks_only_in_settings() {
    let recorded: Value = serde_json::from_slice(&sample("role-describe-consumers.json")).unwrap();
    let (_, _, bytes) = crate::wire::request(Op::RoutingDescribe, &json!({}));
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        recorded["request"]
    );
    let ids: Vec<String> = decode_tasks(&serde_json::to_vec(&recorded["reply"]).unwrap())
        .unwrap()
        .into_iter()
        .map(|task| task.id)
        .collect();
    assert_eq!(
        ids,
        [
            "fixture-alpha.task",
            "fixture-alpha.task.subtask",
            "fixture-beta.job",
            "fixture-standalone"
        ]
    );
}

#[test]
fn one_unreadable_task_does_not_hide_the_others() {
    let reply = br#"{"result":{"consumers":[{"id":"z.work"},null,{"id":"a.task"}]}}"#;
    let ids: Vec<String> = decode_tasks(reply)
        .unwrap()
        .into_iter()
        .map(|task| task.id)
        .collect();
    assert_eq!(ids, ["a.task", "z.work"]);
}

#[test]
fn a_missing_or_ambiguous_task_list_is_not_an_empty_one() {
    for bad in [
        json!({}),
        json!({"consumers":[{}]}),
        json!({"consumers":[{"id":" "}]}),
        json!({"consumers":[{"id":"a"},{"id":"b"},{"id":"a"}]}),
    ] {
        assert!(decode_tasks(&serde_json::to_vec(&json!({"result":bad})).unwrap()).is_err());
    }
    assert!(
        decode_tasks(br#"{"result":{"consumers":[]}}"#)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn check_a_task_uses_the_preview_read_and_keeps_unpriced_distinct_from_free() {
    for (name, consumer, iq, route, cost) in [
        (
            "what-if-mason-50.json",
            "prefrontal.mason",
            50,
            "fixture-metered/strong",
            Some(0.002),
        ),
        (
            "what-if-mason-70.json",
            "prefrontal.mason",
            70,
            "fixture-metered/strong",
            Some(0.002),
        ),
        (
            "what-if-sidekick-30.json",
            "prefrontal.sidekick",
            30,
            "fixture-subscription/standard",
            None,
        ),
    ] {
        let recorded: Value = serde_json::from_slice(&sample(name)).unwrap();
        let query = Query {
            consumer: consumer.into(),
            iqs: [iq],
            eq: None,
        };
        let (_, _, bytes) = crate::wire::request(Op::RoutingWhatIf, &query);
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            recorded["request"],
            "{name}"
        );
        let result = query
            .reply(&serde_json::to_vec(&recorded["reply"]).unwrap())
            .unwrap();
        assert_eq!(result.picked_cost_usd(), cost);
        let pick = result.pick.unwrap();
        assert_eq!(pick.route, route);
        assert_eq!(pick.variant, None);
        let chosen = result.adequate.iter().find(|c| c.route == route).unwrap();
        assert_eq!(chosen.typical_cost_usd(), cost);
        assert_eq!(pick.billing, chosen.billing);
        assert_eq!(
            pick.billing,
            if iq == 30 {
                Billing::Subscription
            } else {
                Billing::PayPerToken
            }
        );
        if iq == 50 {
            assert_eq!(result.excluded.len(), 1);
            assert_eq!(result.excluded[0].reason, "below_floor");
            assert_eq!(result.excluded[0].setting, None);
            assert_eq!(result.excluded[0].route, "fixture-subscription/standard");
        }
    }
}

#[test]
fn explicit_judgment_and_the_address_of_an_exclusion_come_from_the_wire() {
    let recorded: Value =
        serde_json::from_slice(&sample("what-if-operator-exclusion.json")).unwrap();
    let mut query = Query {
        consumer: "prefrontal.sidekick".into(),
        iqs: [30],
        eq: Some(40),
    };
    let (_, _, bytes) = crate::wire::request(Op::RoutingWhatIf, &query);
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        recorded["request"]
    );
    let result = query
        .reply(&serde_json::to_vec(&recorded["reply"]).unwrap())
        .unwrap();
    assert_eq!(result.pick.unwrap().billing, Billing::Subscription);
    assert_eq!(result.excluded.len(), 1);
    let mut row = result.excluded.into_iter().next().unwrap();
    assert_eq!(
        row.rule_pointer(),
        Some("/providers/fixture-metered/pin_only")
    );
    // The reason still names the rule, but it does not supply an address.
    for setting in [Some("built_in"), Some("unknown"), None] {
        row.setting = setting.map(str::to_owned);
        assert_eq!(row.rule_pointer(), None);
    }
    query.eq = Some(0);
    assert_eq!(serde_json::to_value(&query).unwrap()["eq"], 0);
    query.eq = None;
    assert!(serde_json::to_value(&query).unwrap().get("eq").is_none());
}

#[test]
fn a_rule_overriding_the_scorers_reason_points_to_that_rule() {
    let recorded: Value =
        serde_json::from_slice(&sample("what-if-setting-overrides-decommissioned.json")).unwrap();
    let query = Query {
        consumer: "prefrontal.mason".into(),
        iqs: [50],
        eq: None,
    };
    let result = query
        .reply(&serde_json::to_vec(&recorded["reply"]).unwrap())
        .unwrap();
    let [excluded] = result.excluded.as_slice() else {
        panic!("expected one exclusion")
    };
    assert_eq!(excluded.route, "fixture-metered/strong");
    assert_eq!(
        excluded.reason,
        "providers.fixture-metered.pin_only admits the route only when pinned"
    );
    assert_eq!(
        excluded.rule_pointer(),
        Some("/providers/fixture-metered/pin_only")
    );
}

#[test]
fn an_explicit_no_pick_is_not_a_broken_answer_or_a_policy_override() {
    let mut recorded: Value = serde_json::from_slice(&sample("what-if-no-pick.json")).unwrap();
    let query = Query {
        consumer: "prefrontal.mason".into(),
        iqs: [100],
        eq: None,
    };
    let (_, _, bytes) = crate::wire::request(Op::RoutingWhatIf, &query);
    // The recording forces this situation. The desktop asks about saved policy only.
    let request: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        request["params"],
        json!({"consumer":"prefrontal.mason", "iqs":[100]})
    );
    assert!(recorded["request"]["params"]["policy_patch"].is_object());
    let result = query
        .reply(&serde_json::to_vec(&recorded["reply"]).unwrap())
        .unwrap();
    assert!(result.pick.is_none());
    assert_eq!(result.refusal.unwrap().code, "no_route");
    assert!(result.adequate.is_empty());
    assert_eq!(
        result
            .excluded
            .iter()
            .map(Excluded::rule_pointer)
            .collect::<Vec<_>>(),
        [
            Some("/models/fixture-subscription~1standard/not_for"),
            Some("/models/fixture-metered~1strong/not_for"),
        ]
    );
    recorded["reply"]["result"]["results"][0]
        .as_object_mut()
        .unwrap()
        .remove("refusal");
    assert!(
        query
            .reply(&serde_json::to_vec(&recorded["reply"]).unwrap())
            .is_err()
    );
    recorded["reply"]["result"]["results"][0]["refusal"] = json!({"code":"no_route"});
    recorded["reply"]["result"]["results"][0]
        .as_object_mut()
        .unwrap()
        .remove("pick");
    assert!(
        query
            .reply(&serde_json::to_vec(&recorded["reply"]).unwrap())
            .is_err()
    );
}

#[test]
fn a_pick_has_its_own_price_but_needs_an_unambiguous_unit() {
    let mut recorded: Value = serde_json::from_slice(&sample("what-if-mason-50.json")).unwrap();
    let query = Query {
        consumer: "prefrontal.mason".into(),
        iqs: [50],
        eq: None,
    };
    let read = |r: &Value| query.reply(&serde_json::to_vec(&r["reply"]).unwrap());
    let result = &mut recorded["reply"]["result"]["results"][0];
    result["pick"]["cost_usd"] = json!(0.007);
    let mut decision = read(&recorded).unwrap();
    assert_eq!(decision.picked_cost_usd(), Some(0.007));
    assert_eq!(decision.adequate[0].typical_cost_usd(), Some(0.002));
    decision
        .adequate
        .push(read(&recorded).unwrap().adequate.remove(0));
    assert_eq!(decision.picked_cost_usd(), None);
    decision.adequate.clear();
    assert_eq!(decision.picked_cost_usd(), None);
    recorded["reply"]["result"]["results"][0]["refusal"] = json!({"code":"no_route"});
    assert!(read(&recorded).is_err());
}

#[test]
fn only_the_billing_field_says_free_and_only_a_task_price_is_an_estimate() {
    let mut candidate =
        json!({"route":"fixture/model", "cost_usd":0.0, "task_pricing":{"priceUnit":"task"}});
    let read = |value: &Value| serde_json::from_value::<Candidate>(value.clone()).unwrap();
    assert_eq!(read(&candidate).billing, Billing::Unknown);
    assert_eq!(read(&candidate).typical_cost_usd(), Some(0.0));
    candidate["billing"] = json!("free");
    candidate["cost_usd"] = Value::Null;
    assert_eq!(read(&candidate).billing, Billing::Free);
    assert_eq!(read(&candidate).typical_cost_usd(), None);
    candidate["billing"] = json!("new-billing-class");
    candidate["cost_usd"] = json!(0.02);
    candidate["task_pricing"] = json!({});
    assert_eq!(read(&candidate).billing, Billing::Unknown);
    assert_eq!(read(&candidate).typical_cost_usd(), None);
}

#[test]
fn a_comparison_rate_does_not_become_a_per_task_price() {
    let mut recorded: Value = serde_json::from_slice(&sample("what-if-sidekick-30.json")).unwrap();
    let result = &mut recorded["reply"]["result"]["results"][0];
    result["adequate"][0]["cost_usd"] = json!(2.5);
    let query = Query {
        consumer: "prefrontal.sidekick".into(),
        iqs: [30],
        eq: None,
    };
    let bytes = serde_json::to_vec(&recorded["reply"]).unwrap();
    assert_eq!(
        query.reply(&bytes).unwrap().adequate[0].typical_cost_usd(),
        None
    );
    let wrong_task = Query {
        consumer: "prefrontal.mason".into(),
        iqs: [30],
        eq: None,
    };
    assert!(wrong_task.reply(&bytes).is_err());
    let wrong_level = Query {
        consumer: query.consumer,
        iqs: [31],
        eq: None,
    };
    assert!(wrong_level.reply(&bytes).is_err());
}

/// A recorded pair of `route-consumer-titles-v1`, Routing's samples of the
/// optional titles a module may give the tasks it declares.
fn titled(name: &str) -> Value {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/route-consumer-titles-v1");
    serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
}

fn task(id: &str, title: Option<&str>) -> Task {
    Task {
        id: id.into(),
        title: title.map(str::to_owned),
    }
}

/// `role.describe` gives a title only to the exact task that declared one:
/// the untitled child and the settings-only task have none, and the module
/// whose declaration Routing ignored lists nothing.
#[test]
fn a_listed_task_has_only_the_title_declared_for_its_exact_id() {
    let recorded = titled("role-describe.json");
    let (_, _, bytes) = crate::wire::request(Op::RoutingDescribe, &json!({}));
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        recorded["request"]
    );
    let tasks = decode_tasks(&serde_json::to_vec(&recorded["reply"]).unwrap()).unwrap();
    assert_eq!(
        tasks,
        [
            task("fixture-alpha.review", Some("Code review")),
            task("fixture-alpha.review.deep", None),
            task("fixture-alpha.review.quick", Some("Quick review")),
            task("fixture-standalone", None),
        ]
    );
}

/// `route.what_if` puts the title beside `consumer` only for a task that
/// declared one itself: never a parent's title on a declared or undeclared
/// child, nor any on a task only the settings name.
#[test]
fn a_preview_carries_only_its_own_tasks_title() {
    for (name, consumer, title) in [
        (
            "what-if-titled-parent.json",
            "fixture-alpha.review",
            Some("Code review"),
        ),
        (
            "what-if-titled-child.json",
            "fixture-alpha.review.quick",
            Some("Quick review"),
        ),
        (
            "what-if-untitled-child.json",
            "fixture-alpha.review.deep",
            None,
        ),
        (
            "what-if-undeclared-child.json",
            "fixture-alpha.review.other",
            None,
        ),
        ("what-if-settings-only.json", "fixture-standalone", None),
    ] {
        let recorded = titled(name);
        let query = Query {
            consumer: consumer.into(),
            iqs: [50],
            eq: None,
        };
        let (_, _, bytes) = crate::wire::request(Op::RoutingWhatIf, &query);
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            recorded["request"],
            "{name}"
        );
        let decision = query
            .reply(&serde_json::to_vec(&recorded["reply"]).unwrap())
            .unwrap();
        assert_eq!(decision.title.as_deref(), title, "{name}");
        assert_eq!(decision.pick.unwrap().route, "fixture-metered/strong");
    }
}

/// Routing refuses a task whose module declared a two-line title. A title
/// Routing would never accept leaves just its task out of the list, and
/// refuses a preview, which is one object. An explicit null is no title.
#[test]
fn a_title_routing_calls_invalid_is_refused() {
    let recorded = titled("refused-invalid-title.json");
    let query = Query {
        consumer: "fixture-beta.job".into(),
        iqs: [50],
        eq: None,
    };
    let (_, _, bytes) = crate::wire::request(Op::RoutingWhatIf, &query);
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        recorded["request"]
    );
    assert_eq!(recorded["refusal"]["code"], "invalid_request");
    assert!(
        query
            .reply(&serde_json::to_vec(&recorded["refusal"]).unwrap())
            .is_err()
    );

    let declared = &recorded["catalog_entry"]["role_declarations"]["routing/v1"]["consumers"][0];
    let parent = Query {
        consumer: "fixture-alpha.review".into(),
        iqs: [50],
        eq: None,
    };
    let list = titled("role-describe.json")["reply"].clone();
    let preview = titled("what-if-titled-parent.json")["reply"].clone();
    let longest = "x".repeat(60);
    for (title, valid) in [
        (declared["title"].clone(), false),
        (json!(""), false),
        (json!("   "), false),
        (json!("Tab\tseparated"), false),
        (json!("x".repeat(61)), false),
        (json!(5), false),
        (json!(longest), true),
        (json!("Écrire ici"), true),
    ] {
        let mut list = list.clone();
        list["result"]["consumers"][0]["title"] = title.clone();
        let ids: Vec<String> = decode_tasks(&serde_json::to_vec(&list).unwrap())
            .unwrap()
            .into_iter()
            .map(|task| task.id)
            .collect();
        // An invalid title leaves out only its own task; the rest still show.
        let mut expected = vec![
            "fixture-alpha.review.deep",
            "fixture-alpha.review.quick",
            "fixture-standalone",
        ];
        if valid {
            expected.insert(0, "fixture-alpha.review");
        }
        assert_eq!(ids, expected, "{title}");
        let mut preview = preview.clone();
        preview["result"]["title"] = title.clone();
        assert_eq!(
            parent.reply(&serde_json::to_vec(&preview).unwrap()).is_ok(),
            valid,
            "{title}"
        );
    }

    let mut list = list;
    list["result"]["consumers"][0]["title"] = Value::Null;
    assert_eq!(
        decode_tasks(&serde_json::to_vec(&list).unwrap()).unwrap()[0].title,
        None
    );
}

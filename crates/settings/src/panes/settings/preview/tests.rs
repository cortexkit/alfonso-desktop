use super::*;
use serde_json::{Value, json};

/// A listed task no module gave a title.
fn untitled(id: &str) -> Task {
    Task {
        id: id.into(),
        title: None,
    }
}

#[test]
fn a_missing_task_is_not_replaced_by_the_first_one() {
    let mut selection = Selection::default();
    for (reply, failed) in [
        (Err(()), true),
        (Ok(vec![]), false),
        (Ok(vec![untitled("fixture-alpha.task")]), false),
    ] {
        let (mut visit, request) = Visit::listed(reply, &selection);
        assert_eq!(matches!(visit, Visit::ListFailed), failed);
        assert!(request.is_none());
        assert!(visit.check(&selection).is_none());
    }
    selection.task = "fixture-alpha.task".into();
    let (_, query) = Visit::listed(Ok(vec![untitled(&selection.task)]), &selection);
    assert_eq!(query.unwrap().consumer, selection.task);
}

#[test]
fn a_new_choice_invalidates_the_result_without_contacting_a_model() {
    let mut selection = Selection::default();
    let (mut visit, first) = Visit::listed(Ok(vec![untitled(&selection.task)]), &selection);
    assert_eq!(
        serde_json::to_value(first.unwrap()).unwrap(),
        json!({"consumer":"prefrontal.mason","iqs":[70],"eq":0})
    );
    assert!(visit.check(&selection).is_none());
    selection.judgment = 40;
    visit.changed(&selection);
    assert!(!visit.finish(Ok(recorded("mason-70"))));
    let req = visit.check(&selection).unwrap();
    assert_eq!(req.eq, Some(40));
    assert!(visit.finish(Err(())));
    assert!(matches!(
        visit,
        Visit::Listed {
            result: ResultState::Failed,
            ..
        }
    ));
    selection.reasoning = 101;
    assert!(visit.check(&selection).is_none());
    selection.reasoning = 100;
    assert_eq!(visit.check(&selection).unwrap().iqs, [100]);
    assert!(visit.finish(Ok(recorded("no-pick"))));
    assert!(!visit.finish(Err(())));
    assert!(matches!(
        visit,
        Visit::Listed {
            result: ResultState::Ready(_),
            ..
        }
    ));
    visit.changed(&selection);
    assert!(matches!(
        visit,
        Visit::Listed {
            result: ResultState::Changed,
            ..
        }
    ));
}

fn recorded(name: &str) -> Report {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/route-settings-v1.3");
    let pair: Value =
        serde_json::from_slice(&std::fs::read(root.join(format!("what-if-{name}.json"))).unwrap())
            .unwrap();
    let answer: Decision =
        serde_json::from_value(pair["reply"]["result"]["results"][0].clone()).unwrap();
    answer.into()
}

#[test]
fn every_recorded_choice_appears_once_above_the_alternatives() {
    for name in [
        "mason-50",
        "mason-70",
        "sidekick-30",
        "operator-exclusion",
        "setting-overrides-decommissioned",
    ] {
        let report = recorded(name);
        let picked = report.choice(&[]).unwrap();
        assert_eq!(report.other_count(), 1, "{name}");
        let other = report.other(0, &[]).unwrap();
        assert_ne!(other.route, picked.route);
        assert!(report.other(1, &[]).is_none());
        if name.starts_with("mason") {
            assert_eq!(picked.label, "Pay per use");
            assert!(
                picked
                    .explanation
                    .contains("Estimated cost for a typical task:")
            );
            assert_eq!(other.explanation, "Below the task’s requirements.");
        } else {
            assert_eq!(picked.label, "Subscription");
            assert!(!picked.explanation.contains('$'));
            if matches!(
                name,
                "operator-exclusion" | "setting-overrides-decommissioned"
            ) {
                assert_eq!(other.rule, Some("/providers/fixture-metered/pin_only"));
                assert_eq!(other.explanation, "Excluded by the saved rules.");
            } else {
                assert!(other.explanation.starts_with("Eligible"));
            }
        }
    }
}

#[test]
fn no_selection_keeps_the_exclusions_and_exact_setting_addresses() {
    let report = recorded("no-pick");
    assert!(report.choice(&[]).is_none());
    assert_eq!(report.other_count(), 2);
    for (i, path) in [
        "/models/fixture-subscription~1standard/not_for",
        "/models/fixture-metered~1strong/not_for",
    ]
    .into_iter()
    .enumerate()
    {
        let row = report.other(i, &[]).unwrap();
        assert_eq!(row.rule, Some(path));
        assert_eq!(row.label, "Excluded");
        assert!(!row.explanation.contains("prefrontal"));
    }
}

#[test]
fn a_pin_keeps_slashes_in_the_model_and_never_uses_another_choices_price() {
    let answer = json!({
        "iq":70, "pick":{"route":"example/@shop/model/xhigh", "variant":"xhigh", "billing":"per_token", "cost_usd":0.5},
        "adequate":[{"route":"example/@shop/model", "billing":"per_token", "cost_usd":0.08, "task_pricing":{"priceUnit":"task"}}],
        "excluded":[{"route":"unknown/other","reason":"internal policy diagnostic"}]
    });
    let report = Report::from(serde_json::from_value::<Decision>(answer).unwrap());
    let model = |id: &str, name: &str| ModelEntry {
        id: id.into(),
        name: Some(name.into()),
        provider: "Supplier".into(),
        retired: false,
    };
    let models = [
        model("example/@shop/model", "Standard"),
        model("example/@shop/model/xhigh", "Complete name"),
    ];
    assert_eq!(report.choice(&models).unwrap().name, "Complete name");
    let picked = report.choice(&models[..1]).unwrap();
    assert_eq!(picked.name, "Standard");
    assert_eq!(picked.explanation, "Supplier · Extra high effort");
    assert_eq!(
        report.choice(&[]).unwrap().name,
        "example/@shop/model/xhigh"
    );
    assert_eq!(report.other_count(), 2);
    assert_eq!(
        report.other(0, &models).unwrap().explanation,
        "Supplier · Eligible · Estimated cost for a typical task: $0.08."
    );
    let hidden = report.other(1, &models).unwrap();
    assert_eq!(hidden.explanation, "Not available for this task.");
    assert_eq!(hidden.rule, None);
}

#[test]
fn only_a_known_metered_price_is_a_charge_estimate() {
    for kind in [Billing::Free, Billing::Subscription, Billing::Unknown] {
        assert_eq!(priced("Eligible".into(), kind, Some(0.01)), "Eligible");
    }
    assert_eq!(
        priced("Eligible".into(), Billing::PayPerToken, None),
        "Eligible"
    );
    for (usd, price) in [
        (0., "$0.00"),
        (1e-14, "<$0.01"),
        (0.00999999999, "<$0.01"),
        (0.01, "$0.01"),
    ] {
        assert_eq!(
            priced(String::new(), Billing::PayPerToken, Some(usd)),
            format!("Estimated cost for a typical task: {price}.")
        );
    }
}

fn schema(raw: Value) -> crate::wire::settings::Schema {
    crate::wire::settings::decode_schema(
        json!({"module_id": "router", "schema_digest": "d", "schema": raw})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

/// The schema Routing serves now, as the recordings' pointers meet it.
fn served() -> crate::wire::settings::Schema {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/route-settings-schema-v1.2/served.json");
    schema(serde_json::from_slice(&std::fs::read(root).unwrap()).unwrap())
}

#[test]
fn view_rule_opens_only_a_pointer_one_declaration_holds_at_everywhere() {
    let served = served();
    for (name, rows) in [("no-pick", 2), ("operator-exclusion", 1)] {
        let report = recorded(name);
        for i in report.other_count() - rows..report.other_count() {
            let rule = report.other(i, &[]).unwrap().rule.unwrap();
            assert!(opens_rule(&served, rule), "{rule}");
        }
    }
    for pointer in [
        // The model key keeps its slash only escaped.
        "/models/fixture-subscription/standard/not_for",
        "/models/fixture-subscription~1standard/no_such_rule",
        "/no_such_section",
        // Only each provider's own switch allows paid fallback.
        "/accounts/metered_fallback",
        "",
        "not_for",
    ] {
        assert!(!opens_rule(&served, pointer), "{pointer}");
    }
    // Two key patterns that both match one name leave it ambiguous.
    let ambiguous = schema(json!({"type": "object", "properties": {"models": {
        "type": "object", "patternProperties": {
            "^a": {"type": "object", "properties": {"not_for": {"type": "array"}}},
            "b$": {"type": "object", "properties": {"not_for": {"type": "array"}}}
        }
    }}}));
    assert!(opens_rule(&ambiguous, "/models/ac/not_for"));
    assert!(!opens_rule(&ambiguous, "/models/ab/not_for"));
}

#[test]
fn the_estimate_note_goes_only_with_a_shown_estimate() {
    assert!(recorded("mason-70").estimates());
    for name in ["sidekick-30", "operator-exclusion", "no-pick"] {
        assert!(!recorded(name).estimates(), "{name}");
    }
    let unpriced = json!({
        "iq": 70, "pick": {"route": "a/b", "billing": "per_token", "cost_usd": 0.5},
        "adequate": [{"route": "a/b", "billing": "per_token", "cost_usd": 0.5}],
        "excluded": []
    });
    let report = Report::from(serde_json::from_value::<Decision>(unpriced).unwrap());
    assert!(
        !report.estimates(),
        "a price without a task unit is no estimate"
    );
}

/// A task is named by the title Routing gave its exact id, else by the
/// known name of its exact id, else by the id; a child with no title of
/// its own never takes its parent's. The spoken label keeps the id.
#[test]
fn a_task_is_named_by_its_own_title_then_its_known_name_then_its_id() {
    let titled = Task {
        id: "fixture-alpha.review".into(),
        title: Some("Code review".into()),
    };
    assert_eq!(task_words(&titled), "Code review");
    assert_eq!(
        task_spoken(&titled),
        "Task: Code review, fixture-alpha.review"
    );
    let child = untitled("fixture-alpha.review.deep");
    assert_eq!(task_words(&child), "fixture-alpha.review.deep");
    assert_eq!(task_spoken(&child), "Task: fixture-alpha.review.deep");
    let known = untitled("prefrontal.mason");
    assert_eq!(task_words(&known), "Delegated work");
    assert_eq!(
        task_spoken(&known),
        "Task: Delegated work, prefrontal.mason"
    );
    assert_eq!(
        task_words(&untitled("prefrontal.mason.review")),
        "prefrontal.mason.review"
    );
    let renamed = Task {
        title: Some("Delegation".into()),
        ..known
    };
    assert_eq!(task_words(&renamed), "Delegation", "Routing's title first");
}

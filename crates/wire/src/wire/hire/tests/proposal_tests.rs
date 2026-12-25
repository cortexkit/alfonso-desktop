use super::*;

fn pending(row: Value) -> Pending {
    let body = serde_json::to_vec(&json!({"result": [row]})).unwrap();
    let (mut rows, unreadable) = asks::pending(&body).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    rows.pop().unwrap()
}

fn open_hire() -> Value {
    case("ask-list-open-proposals")["reply"]["result"][0].take()
}

fn lookup(row: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&json!({"result": row})).unwrap())
}

fn review_before_answer(mut answered: Value, keep_agent: bool) -> Pending {
    let fields = answered.as_object_mut().unwrap();
    for key in [
        "answer",
        "answeredAt",
        "answeredAtMs",
        "answeredBy",
        "resolution",
    ] {
        fields.remove(key);
    }
    if !keep_agent {
        answered["hireDecision"]
            .as_object_mut()
            .unwrap()
            .remove("resultAgentId");
    }
    pending(answered)
}

#[test]
fn unrecognized_parts_of_a_proposal_distinguish_its_review() {
    let mut row = open_hire();
    row["hireDecision"]["placement"] = json!({
        "workspace_id": "workspace-ocean", "role": "workspace_head", "reports_to": "head-a"
    });
    let first = pending(row.clone());
    row["hireDecision"]["placement"]["reports_to"] = json!("head-b");
    let second = pending(row.clone());
    assert_eq!(
        first.ask.hire, second.ask.hire,
        "neither placement can be edited"
    );
    assert_ne!(ProposalIdentity::of(&first), ProposalIdentity::of(&second));
    row["hireDecision"]["newServiceField"] = json!({"mode": ["one", "two"]});
    let third = pending(row);
    assert_eq!(second.ask.hire, third.ask.hire);
    assert_ne!(ProposalIdentity::of(&second), ProposalIdentity::of(&third));
}

#[test]
fn only_the_paired_form_blocks_unrepresentable_frozen_fields() {
    let served = open_hire()["hireDecision"].take();
    let check = |raw: &Value, local, paired| {
        let Some(Decision::Hire(hire)) = decision(raw) else {
            panic!("a proposed hire")
        };
        assert_eq!(hire.changeable(), local, "{raw}");
        assert_eq!(hire.paired_changeable(raw), paired, "{raw}");
    };
    check(&served, true, true);
    for (field, value) in [
        ("/placement/hire", json!("true")),
        ("/placement/workspace_id", json!(7)),
        ("/placement/reports_to", json!("another-head")),
        ("/start_folder", json!([])),
        ("/harness", json!("pi")),
    ] {
        let mut changed = served.clone();
        let (parent, key) = field.rsplit_once('/').unwrap();
        changed.pointer_mut(parent).unwrap()[key] = value;
        check(&changed, true, false);
    }
    let mut workspace = served;
    workspace["placement"] = json!({"workspace_id": "workspace-ocean", "role": "workspace_head"});
    check(&workspace, true, true);
    workspace["placement"]["reports_to"] = json!("another-head");
    check(&workspace, false, false);
}

#[test]
fn a_matching_approval_lookup_confirms_the_original_hire_or_retirement() {
    let open = case("ask-list-open-proposals")["reply"]["result"].take();
    for (fixture, opened, resolution, made) in [
        (
            "ask-answered-hire-started",
            Some(&open[0]),
            "started",
            Some("agent_00000017"),
        ),
        (
            "ask-answered-hire-partial",
            None,
            "runner_unsupported",
            Some("agent_00000018"),
        ),
        ("ask-answered-retire", Some(&open[1]), "retired", None),
    ] {
        let sample = case(fixture);
        let row = opened.map_or_else(
            || review_before_answer(sample["reply"]["result"].clone(), false),
            |row| pending(row.clone()),
        );
        let reviewed = ProposalIdentity::of(&row).unwrap();
        assert_eq!(
            reviewed_outcome_reply(&reviewed, None, served(&sample)),
            Ok(Some(Outcome {
                resolution: Some(resolution.into()),
                made: made.map(str::to_owned)
            })),
            "{fixture}"
        );
        assert_eq!(
            reviewed_outcome_reply(&reviewed, None, lookup(&Value::Null)),
            Ok(None)
        );
    }
}

#[test]
fn approval_lookup_rejects_replaced_or_unreadable_identity_members() {
    let mut echoed = case("ask-answered-hire-started")["reply"]["result"].take();
    echoed["hireDecision"]["notDrawnYet"] = json!({"nested": [1, 2]});
    let reviewed = ProposalIdentity::of(&review_before_answer(echoed.clone(), false)).unwrap();
    for (field, value) in [
        ("/requestID", json!("same-decision-different-ask")),
        ("/requestID", json!(17)),
        ("/askerAgentID", json!("a-different-head")),
        ("/askerAgentID", json!("  ")),
        ("/revision", json!(2)),
        ("/revision", json!("1")),
        ("/revision", Value::Null),
        ("/answer", json!("Decline")),
        ("/hireDecision", json!("unreadable")),
        ("/hireDecision/action", json!("retire")),
        ("/hireDecision/placement/project_id", json!("elsewhere")),
        ("/hireDecision/notDrawnYet/nested", json!([2, 1])),
        ("/hireDecision/anotherNewField", json!(true)),
        ("/hireDecision/resultAgentId", json!(" \n")),
        ("/hireDecision/resultAgentId", json!(42)),
        ("/hireDecision/resultAgentId", Value::Null),
        ("/resolution", json!({"state": "started"})),
    ] {
        let mut changed = echoed.clone();
        let (parent, key) = field.rsplit_once('/').unwrap();
        changed.pointer_mut(parent).unwrap()[key] = value;
        assert_eq!(
            reviewed_outcome_reply(&reviewed, None, lookup(&changed)),
            Err(Failure::Unanswered),
            "{field}: {changed}"
        );
    }
    for key in ["requestID", "askerAgentID", "answer", "hireDecision"] {
        let mut missing = echoed.clone();
        missing.as_object_mut().unwrap().remove(key).unwrap();
        assert_eq!(
            reviewed_outcome_reply(&reviewed, None, lookup(&missing)),
            Err(Failure::Unanswered),
            "missing {key}"
        );
    }
    echoed["revision"] = json!(1);
    echoed["answeredBy"] = json!("another-device");
    echoed["answeredAtMs"] = json!(8);
    assert!(reviewed_outcome_reply(&reviewed, None, lookup(&echoed)).is_ok());
    let mut retire = case("ask-answered-retire")["reply"]["result"].take();
    let reviewed = ProposalIdentity::of(&review_before_answer(retire.clone(), false)).unwrap();
    retire["hireDecision"]["resultAgentId"] = json!("unexpected-result");
    assert_eq!(
        reviewed_outcome_reply(&reviewed, None, lookup(&retire)),
        Err(Failure::Unanswered)
    );
}

#[test]
fn approval_lookup_compares_original_pick_lists_not_the_selections_sent() {
    let pinned: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/hire-persona-v1.10/samples.json"
    ))
    .unwrap();
    let row = pending(pinned["catalog-card-with-picks"]["reply"]["result"][0].clone());
    let reviewed = ProposalIdentity::of(&row).unwrap();
    let sample = &pinned["catalog-approve-with-picks"];
    let mut echoed = sample["reply"]["result"]["request"].clone();
    assert_eq!(
        reviewed_outcome_reply(&reviewed, None, lookup(&echoed)),
        Ok(Some(Outcome {
            resolution: None,
            made: None
        }))
    );
    echoed["hireDecision"]["picks"] = sample["request"]["params"]["selections"].clone();
    assert_eq!(
        reviewed_outcome_reply(&reviewed, None, lookup(&echoed)),
        Err(Failure::Unanswered)
    );
}

use alfonso_core::wire::setting_status::{
    Error, PlanChainError, StatusError, StatusEvidence, SubjectRecord,
};
use serde_json::{Value, json};
use subc_control::config::{ConfigControlResponse, ConfigFleetSubject};
use subc_protocol::fleet_settings::FleetRecordState::{self, AppliedOverridden, Refused, Waiting};

const MODULE: &str = "a";
const POINTER: &str = "/limit";
const ACCEPTED: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const PENDING: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const PLAN: &str = "ffffffffffffffffffffffffffffffff";
const ACCEPTED_DIGEST: &str = "be5561e2b067bebc25ca7dfd404ff9bc1ab37486863e3a1289a14c0504638932";
const PENDING_DIGEST: &str = "bdcad06fac0244ef9858f9868e586b8384b01e901f2cdc79759dbfe1817c7053";

fn saved_subject() -> Value {
    let reply: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-settings-v1/fleet-status.json"
    ))
    .unwrap();
    reply["reply"]["subjects"][0].clone()
}

fn rows(subjects: &[Value]) -> Vec<ConfigFleetSubject> {
    match serde_json::from_value(json!({"op":"config.fleet_status", "subjects": subjects})).unwrap()
    {
        ConfigControlResponse::FleetStatus { subjects } => subjects,
        _ => panic!("expected a fleet status reply"),
    }
}

fn read(subjects: &[Value], held_id: Option<&str>) -> Result<StatusEvidence, StatusError> {
    StatusEvidence::from_status(&rows(subjects), MODULE, POINTER, held_id)
}

fn foreign(id: &str) -> Value {
    json!({
        "module_id": "demo", "pointer": "/spend_limits/project",
        "subject_key": "d10c599a926e27ee06f3cd2618c5178d",
        "record_id": id, "state": "applied", "generation": 1, "overridden": [],
        "reason": "schema_damaged"
    })
}

fn assert_record(
    record: &SubjectRecord,
    id: &str,
    digest: &str,
    generation: u64,
    state: FleetRecordState,
) {
    assert_eq!(record.key().id(), id);
    assert_eq!(record.key().digest(), digest);
    assert_eq!(record.generation(), generation);
    assert_eq!(record.state(), state);
}

#[test]
fn next_plan_supersedes_the_waiting_or_refused_same_generation_head() {
    for (wire_state, state) in [("waiting", Waiting), ("refused", Refused)] {
        let mut row = saved_subject();
        row["pending"]["generation"] = json!(1);
        row["pending"]["state"] = json!(wire_state);
        let evidence = read(&[row], None).unwrap();
        assert_record(
            evidence.newest().unwrap(),
            PENDING,
            PENDING_DIGEST,
            1,
            state,
        );
        assert_eq!(
            evidence.check_plan(PLAN, 2, Some(PENDING)),
            Ok(()),
            "{wire_state}"
        );
        assert_eq!(
            evidence.check_plan(PLAN, 2, Some(ACCEPTED)),
            Err(PlanChainError::Predecessor),
            "{wire_state}"
        );
        assert_eq!(
            evidence.check_plan(PLAN, 3, Some(PENDING)),
            Err(PlanChainError::Predecessor)
        );
    }
}

#[test]
fn newest_row_can_be_pending_only_or_separated_by_a_generation_gap() {
    let mut row = saved_subject();
    row["pending"]["generation"] = json!(5);
    row["pending"]["record_id"] = json!("90000000000000000000000000000000");
    let evidence = read(&[row], None).unwrap();
    let id = "90000000000000000000000000000000";
    assert_record(evidence.newest().unwrap(), id, PENDING_DIGEST, 5, Refused);
    assert_eq!(evidence.check_plan(PLAN, 6, Some(id)), Ok(()));

    let mut row = saved_subject();
    row.as_object_mut().unwrap().remove("pending");
    row["state"] = json!("waiting");
    let evidence = read(&[row], None).unwrap();
    assert_record(
        evidence.newest().unwrap(),
        ACCEPTED,
        ACCEPTED_DIGEST,
        1,
        Waiting,
    );
    assert_eq!(evidence.check_plan(PLAN, 2, Some(ACCEPTED)), Ok(()));
}

#[test]
fn an_accepted_clear_is_visible() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-settings-v1/fleet-map-c-clear-project-status.json"
    ))
    .unwrap();
    let rows = rows(fixture["reply"]["subjects"].as_array().unwrap());
    let evidence =
        StatusEvidence::from_status(&rows, "demo", "/spend_limits/project", None).unwrap();
    let id = "44444444444444444444444444444444";
    assert_record(
        evidence.newest().unwrap(),
        id,
        "5416bf1f5b5987bcdba967560f626cac99cd58c52b48e79137bd7b24bbbaafe7",
        1,
        AppliedOverridden,
    );
    assert_eq!(evidence.check_plan(PLAN, 2, Some(id)), Ok(()));
    assert_eq!(
        evidence.check_plan(PLAN, 1, None),
        Err(PlanChainError::Predecessor)
    );
}

#[test]
fn absent_subject_does_not_infer_generation_one_and_chain_cannot_overflow() {
    let evidence = read(&[], None).unwrap();
    assert!(evidence.subject().is_none());
    assert!(evidence.newest().is_none());
    assert_eq!(evidence.check_plan(PLAN, 1, None), Ok(()));
    assert_eq!(evidence.check_plan(PLAN, 2, Some(ACCEPTED)), Ok(()));
    for (generation, supersedes) in [(0, None), (2, None), (1, Some(ACCEPTED))] {
        assert_eq!(
            evidence.check_plan(PLAN, generation, supersedes),
            Err(PlanChainError::InvalidGeneration)
        );
    }
    assert_eq!(
        evidence.check_plan(PLAN, 2, Some(PLAN)),
        Err(PlanChainError::Predecessor)
    );

    let mut row = saved_subject();
    row["pending"]["generation"] = json!(u64::MAX);
    assert_eq!(
        read(&[row], None)
            .unwrap()
            .check_plan(PLAN, u64::MAX, Some(PENDING)),
        Err(PlanChainError::Predecessor)
    );
}

#[test]
fn foreign_subject_key_claim_is_ambiguous_with_or_without_the_subject() {
    let subject = saved_subject();
    for (field, value) in [("module_id", "demo"), ("pointer", "/another")] {
        let mut claimant = subject.clone();
        claimant[field] = json!(value);
        claimant["record_id"] = json!("1".repeat(32));
        claimant["pending"]["record_id"] = json!("2".repeat(32));
        assert!(
            matches!(read(&[claimant.clone()], None), Err(StatusError::Ambiguous)),
            "a foreign {field} claiming the key cannot establish an absent subject"
        );
        assert!(
            matches!(
                read(&[subject.clone(), claimant], None),
                Err(StatusError::Ambiguous)
            ),
            "a valid matching row cannot excuse a foreign {field} claiming the key"
        );
    }
}

#[test]
fn a_selected_row_reader_error_is_damage_not_absence() {
    for (field, value) in [
        ("/reason", json!("schema_damaged")),
        ("/record_digest", Value::Null),
        ("/pending/reason", json!("schema_damaged")),
        ("/pending/record_digest", Value::Null),
        ("/pending/record_id", json!(ACCEPTED)),
    ] {
        let mut subject = saved_subject();
        subject["reason"] = Value::Null;
        *subject.pointer_mut(field).unwrap() = value;
        assert!(
            matches!(read(&[subject], None), Err(StatusError::Damaged(_))),
            "{field}"
        );
    }
    let selected_id_collision = read(&[saved_subject(), foreign(ACCEPTED)], None);
    assert!(matches!(
        selected_id_collision,
        Err(StatusError::Damaged(Error::RepeatedId))
    ));
}

#[test]
fn foreign_row_damage_content_and_order_do_not_enter_frozen_evidence() {
    let subject = saved_subject();
    let before = read(std::slice::from_ref(&subject), None).unwrap();
    let mut damaged = foreign(&"1".repeat(32));
    damaged["record_digest"] = json!("1".repeat(64));
    let mut no_digest = foreign(&"2".repeat(32));
    no_digest.as_object_mut().unwrap().remove("reason");

    let reordered = read(&[no_digest.clone(), subject.clone(), damaged.clone()], None).unwrap();
    assert_eq!(reordered.subject(), before.subject());
    assert_eq!(reordered.check_plan(PLAN, 3, Some(PENDING)), Ok(()));

    damaged["generation"] = json!(5);
    no_digest["record_id"] = json!("3".repeat(32));
    let after = read(&[damaged, no_digest, subject], Some(PLAN)).unwrap();
    assert_eq!(after.subject(), before.subject());
}

#[test]
fn every_selected_field_is_frozen_even_beneath_an_identical_pending_head() {
    let base = saved_subject();
    let before = read(std::slice::from_ref(&base), None).unwrap();
    for (field, value) in [
        ("/record_id", json!("1".repeat(32))),
        ("/record_digest", json!("1".repeat(64))),
        ("/generation", json!(2)),
        ("/state", json!("applied_overridden")),
        ("/reason", json!("local_override")),
        ("/overridden", json!(["/limit/day"])),
        ("/pending/record_id", json!("2".repeat(32))),
        ("/pending/record_digest", json!("2".repeat(64))),
        ("/pending/generation", json!(3)),
        ("/pending/state", json!("waiting")),
        ("/pending/reason", json!("set_failed")),
    ] {
        let mut subject = base.clone();
        subject["reason"] = Value::Null;
        *subject.pointer_mut(field).unwrap() = value;
        let after = read(&[subject], None).unwrap();
        assert_ne!(after.subject(), before.subject(), "{field}");
        if !field.starts_with("/pending/") {
            assert_eq!(after.newest(), before.newest(), "{field}");
        }
    }
}

#[test]
fn id_scan_checks_both_records_of_every_row_even_without_a_selected_subject() {
    for in_pending in [false, true] {
        let mut other = foreign(PLAN);
        if in_pending {
            other["record_id"] = json!("1".repeat(32));
            other["pending"] = json!({"record_id": PLAN, "generation": 2, "state": "waiting"});
        }
        for selected in [vec![], vec![saved_subject()]] {
            let present = !selected.is_empty();
            let mut rows = selected;
            rows.push(other.clone());
            let evidence = read(&rows, None).unwrap();
            assert_eq!(evidence.subject().is_some(), present);
            let (generation, supersedes) = if present {
                (3, Some(PENDING))
            } else {
                (1, None)
            };
            assert_eq!(
                evidence.check_plan(PLAN, generation, supersedes),
                Err(PlanChainError::VisibleId)
            );
            assert!(matches!(
                read(&rows, Some(PLAN)),
                Err(StatusError::Ambiguous)
            ));
        }
    }

    let evidence = read(&[saved_subject()], None).unwrap();
    for id in [ACCEPTED, PENDING] {
        assert_eq!(
            evidence.check_plan(id, 3, Some(PENDING)),
            Err(PlanChainError::VisibleId)
        );
    }
}

#[test]
fn a_held_id_matches_either_selected_record_but_never_a_foreign_one() {
    let subject = saved_subject();
    for (id, digest) in [(ACCEPTED, ACCEPTED_DIGEST), (PENDING, PENDING_DIGEST)] {
        let evidence = read(std::slice::from_ref(&subject), Some(id)).unwrap();
        let matched = evidence.subject().unwrap().record(id).unwrap();
        assert_eq!(matched.key().id(), id);
        assert_eq!(matched.key().digest(), digest);

        let foreign_claim = read(&[subject.clone(), foreign(id)], Some(id));
        assert!(matches!(foreign_claim, Err(StatusError::Ambiguous)));
    }
    let missing = read(&[subject], Some(PLAN)).unwrap();
    assert!(missing.subject().unwrap().record(PLAN).is_none());
}

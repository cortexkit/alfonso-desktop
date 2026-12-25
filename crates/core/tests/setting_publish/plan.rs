use alfonso_core::wire::{
    setting_status::{PlanBinding, PlanChainError, PlanError, StatusEvidence, ValidatedPlan},
    settings::{Edit, EditAction},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use cortexkit_fleet_records::{Record, SettingSubject, setting_subject_key};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subc_control::config::{ConfigFleetPlan, ConfigFleetSubject};

const MODULE: &str = "spend";
const POINTER: &str = "/limit";
const MACHINE: &str = "0123456789abcdef0123456789abcdef";
const SIGNER: &str = "c8f193e678e762f9c4b28fc9e11a6e43d5cd792d2e1e376e56b80a76f22744ac";
const REGISTERED: u64 = 1_700_000_000_000;
const SAFE_MAX: i64 = (1 << 53) - 1;
const PLAN_ID: &str = "ffffffffffffffffffffffffffffffff";
const PREDECESSOR: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER_ID: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn fixture_plan() -> ConfigFleetPlan {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-settings-v1/fleet-plan.json"
    ))
    .unwrap();
    ConfigFleetPlan::from_reply(&serde_json::to_vec(&fixture["reply"]).unwrap()).unwrap()
}

fn binding() -> PlanBinding<'static> {
    PlanBinding {
        registered_at_ms: REGISTERED,
        signer_fingerprint: SIGNER,
    }
}

fn edit(action: EditAction) -> Edit {
    Edit {
        module_id: MODULE.into(),
        path: POINTER.into(),
        layer: "fleet".into(),
        workspace_id: None,
        project_id: None,
        action,
    }
}

fn set(value: Value) -> Edit {
    edit(EditAction::Set(value))
}

fn amount() -> Edit {
    set(json!(12))
}

fn absent() -> StatusEvidence {
    StatusEvidence::from_status(&[], MODULE, POINTER, None).unwrap()
}

fn subject_key(module: &str, pointer: &str) -> String {
    setting_subject_key(&SettingSubject {
        guard: module.into(),
        key: pointer.into(),
    })
}

fn row(module: &str, id: &str, generation: u64) -> ConfigFleetSubject {
    serde_json::from_value(json!({
        "module_id": module,
        "pointer": POINTER,
        "subject_key": subject_key(module, POINTER),
        "record_id": id,
        "record_digest": "43dd894fc7d7d865849223276c0523a8175ff3cd29a2f20c6d734b23fe87cbfb",
        "state": "applied",
        "generation": generation,
        "overridden": [],
    }))
    .unwrap()
}

fn visible(row: ConfigFleetSubject) -> StatusEvidence {
    StatusEvidence::from_status(&[row], MODULE, POINTER, None).unwrap()
}

// Re-encode the projection so refusal of a bad field or payload cannot be
// explained by a stale projection. The record decoder still checks validity.
fn reencode(plan: &mut ConfigFleetPlan) {
    plan.record_b64url = URL_SAFE_NO_PAD.encode(serde_jcs::to_vec(&plan.record).unwrap());
}

fn with_payload(payload: &[u8]) -> ConfigFleetPlan {
    let mut plan = fixture_plan();
    plan.record["value_digest"] = json!(hex::encode(Sha256::digest(payload)));
    plan.payload_b64url = URL_SAFE_NO_PAD.encode(payload);
    reencode(&mut plan);
    plan
}

fn validate(
    plan: ConfigFleetPlan,
    edit: &Edit,
    status: &StatusEvidence,
) -> Result<ValidatedPlan, PlanError> {
    ValidatedPlan::validate(plan, edit, status, binding())
}

#[test]
fn daemon_plan_and_published_receipt_bind_the_exact_unsigned_bytes() {
    let answers: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/fleet-setting-publish-v1.3/cases.json"
    ))
    .unwrap();
    let published = answers["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "daemon-plan-published")
        .unwrap();
    let params = &published["request"]["params"];
    let plan = validate(
        fixture_plan(),
        &amount(),
        &visible(row(MODULE, PREDECESSOR, 1)),
    )
    .unwrap();

    assert_eq!(plan.record_key().id(), PLAN_ID);
    assert_eq!(published["reply"]["result"]["record_id"], PLAN_ID);
    assert_eq!(
        plan.record_key().digest(),
        "7cd8dd8cd72d816e4c24afd10f4b485f92e9534ff1256d737b7ce3958c86646d"
    );
    assert!(params["record_b64url"].as_str() == Some(plan.record_b64url()));
    assert!(params["payload_b64url"].as_str() == Some(plan.payload_b64url()));
    let raw = URL_SAFE_NO_PAD.decode(plan.record_b64url()).unwrap();
    assert!(matches!(Record::decode(&raw).unwrap(), Record::Setting(_)));
    assert_eq!(
        hex::encode(Sha256::digest(plan.signing_message())),
        "685dbd8a88cddadd92ef723d62d50b2fadb19d1d411f8698dc67152e33f94187"
    );
}

#[test]
fn clear_is_distinct_from_a_set_and_must_be_true() {
    let clear = edit(EditAction::Remove);
    let plan = validate(with_payload(br#"{"clear":true}"#), &clear, &absent()).unwrap();
    assert!(URL_SAFE_NO_PAD.decode(plan.payload_b64url()).unwrap() == br#"{"clear":true}"#);
    for (payload, intent) in [
        (br#"{"clear":false}"#.as_slice(), &clear),
        (br#"{"set":null}"#, &clear),
        (br#"{"clear":true}"#, &set(Value::Null)),
        (br#"{"clear":true,"set":12}"#, &clear),
    ] {
        assert_eq!(
            validate(with_payload(payload), intent, &absent()).err(),
            Some(PlanError::PayloadMismatch)
        );
    }
}

#[test]
fn the_projection_cannot_change_any_record_field() {
    for (field, changed) in [
        ("fleet_id", json!("another-fleet")),
        ("generation", json!(3)),
        ("id", json!(OTHER_ID)),
        ("issued_at_ms", json!(REGISTERED + 1)),
        ("issuer", json!(OTHER_ID)),
        ("kind", json!("fleet-grant/v1")),
        ("subject", json!({"guard": MODULE, "key": "/other"})),
        ("supersedes", json!(OTHER_ID)),
        ("value_digest", json!("b".repeat(64))),
        ("extra", Value::Null),
    ] {
        let mut plan = fixture_plan();
        plan.record[field] = changed;
        assert_eq!(
            validate(plan, &amount(), &absent()).err(),
            Some(PlanError::Projection),
            "projection field: {field}"
        );
    }
    let mut plan = fixture_plan();
    plan.record.as_object_mut().unwrap().remove("supersedes");
    assert_eq!(
        validate(plan, &amount(), &absent()).err(),
        Some(PlanError::Projection)
    );
}

#[test]
fn a_coherent_record_must_still_match_the_intent_and_identity() {
    for (field, changed, expected) in [
        ("kind", json!("fleet-grant/v1"), PlanError::RecordFormat),
        ("id", json!("F".repeat(32)), PlanError::RecordFormat),
        ("issuer", json!(OTHER_ID), PlanError::Issuer),
        ("issuer", json!(MACHINE), PlanError::Issuer),
        ("issuer", json!("other"), PlanError::Issuer),
        ("fleet_id", json!(""), PlanError::FleetId),
        ("fleet_id", json!(" \t"), PlanError::FleetId),
        (
            "value_digest",
            json!("b".repeat(64)),
            PlanError::PayloadDigest,
        ),
    ] {
        let mut plan = fixture_plan();
        plan.record[field] = changed;
        reencode(&mut plan);
        assert_eq!(
            validate(plan, &amount(), &absent()).err(),
            Some(expected),
            "record field: {field}"
        );
    }

    let mut plan = fixture_plan();
    plan.subject_key = subject_key(MODULE, "/other");
    assert_eq!(
        validate(plan.clone(), &amount(), &absent()).err(),
        Some(PlanError::Subject)
    );
    plan.record["subject"]["key"] = json!("/other");
    reencode(&mut plan);
    assert_eq!(
        validate(plan, &amount(), &absent()).err(),
        Some(PlanError::Subject)
    );

    let mut plan = fixture_plan();
    plan.record["subject"]["guard"] = json!("other");
    plan.subject_key = subject_key("other", POINTER);
    reencode(&mut plan);
    assert_eq!(
        validate(plan, &amount(), &absent()).err(),
        Some(PlanError::Subject)
    );

    let mut plan = fixture_plan();
    plan.record["fleet_id"] = json!("another-fleet");
    reencode(&mut plan);
    let checked = validate(plan.clone(), &amount(), &absent()).unwrap();
    assert!(checked.record_b64url() == plan.record_b64url);

    let mut wrong_signer = binding();
    wrong_signer.signer_fingerprint = MACHINE;
    assert_eq!(
        ValidatedPlan::validate(fixture_plan(), &amount(), &absent(), wrong_signer).err(),
        Some(PlanError::SignerFingerprint)
    );
}

#[test]
fn absent_status_for_another_subject_cannot_bind_the_plan() {
    let correct = absent();
    assert!(correct.subject().is_none());
    assert!(validate(fixture_plan(), &amount(), &correct).is_ok());
    for (module, path) in [("other", POINTER), (MODULE, "/other")] {
        let swapped = StatusEvidence::from_status(&[], module, path, None).unwrap();
        assert!(swapped.subject().is_none());
        assert_eq!(
            validate(fixture_plan(), &amount(), &swapped).err(),
            Some(PlanError::StatusSubject),
            "an empty read for another subject cannot bind the intended edit"
        );
    }
}

#[test]
fn malformed_padded_or_altered_bytes_do_not_bind() {
    for junk in ["+//A", "e30=", "e31", "%"] {
        let mut plan = fixture_plan();
        plan.record_b64url = junk.into();
        assert_eq!(
            validate(plan, &amount(), &absent()).err(),
            Some(PlanError::RecordEncoding)
        );
        let mut plan = fixture_plan();
        plan.payload_b64url = junk.into();
        assert_eq!(
            validate(plan, &amount(), &absent()).err(),
            Some(PlanError::PayloadEncoding)
        );
    }

    let mut plan = fixture_plan();
    let mut bytes = URL_SAFE_NO_PAD.decode(&plan.record_b64url).unwrap();
    bytes.push(b' ');
    plan.record_b64url = URL_SAFE_NO_PAD.encode(bytes);
    assert_eq!(
        validate(plan, &amount(), &absent()).err(),
        Some(PlanError::RecordFormat)
    );

    let mut plan = fixture_plan();
    plan.payload_b64url = URL_SAFE_NO_PAD.encode(br#"{"set":13}"#);
    assert_eq!(
        validate(plan, &amount(), &absent()).err(),
        Some(PlanError::PayloadMismatch)
    );
}

#[test]
fn duplicate_json_is_rejected_in_both_encoded_parts() {
    let mut plan = fixture_plan();
    let mut bytes = URL_SAFE_NO_PAD.decode(&plan.record_b64url).unwrap();
    assert_eq!(bytes.pop(), Some(b'}'));
    bytes.extend_from_slice(br#", "id":"ffffffffffffffffffffffffffffffff"}"#);
    plan.record_b64url = URL_SAFE_NO_PAD.encode(bytes);
    assert_eq!(
        validate(plan, &amount(), &absent()).err(),
        Some(PlanError::RecordFormat)
    );
    for (payload, intended) in [
        (br#"{"set":12,"set":12}"#.as_slice(), amount()),
        (br#"{"set":{"day":12,"day":12}}"#, set(json!({"day":12}))),
    ] {
        assert_eq!(
            validate(with_payload(payload), &intended, &absent()).err(),
            Some(PlanError::PayloadJson)
        );
    }
}

#[test]
fn issue_time_is_a_positive_safe_integer_not_earlier_than_registration() {
    let mut at_zero = binding();
    at_zero.registered_at_ms = 0;
    for (time, registration, expected_error) in [
        (json!(REGISTERED), binding(), None),
        (json!(SAFE_MAX), binding(), None),
        (json!(REGISTERED - 1), binding(), Some(PlanError::IssueTime)),
        (json!(0), at_zero, Some(PlanError::IssueTime)),
        (
            json!(SAFE_MAX + 1),
            binding(),
            Some(PlanError::RecordFormat),
        ),
        (json!(-1), binding(), Some(PlanError::RecordFormat)),
        (
            json!(REGISTERED as f64 + 0.5),
            binding(),
            Some(PlanError::RecordFormat),
        ),
    ] {
        let mut plan = fixture_plan();
        plan.record["issued_at_ms"] = time.clone();
        reencode(&mut plan);
        assert_eq!(
            ValidatedPlan::validate(plan, &amount(), &absent(), registration).err(),
            expected_error,
            "issued_at_ms: {time}"
        );
    }
}

#[test]
fn an_absent_subject_does_not_imply_generation_one() {
    let before = absent();
    let after = absent();
    assert!(before.subject().is_none() && after.subject().is_none());
    for status in [&before, &after] {
        for (generation, supersedes, accepted) in [
            (0, None, false),
            (1, None, true),
            (2, None, false),
            (2, Some(PREDECESSOR), true),
            (1, Some(PREDECESSOR), false),
            (2, Some(PLAN_ID), false),
            (SAFE_MAX, Some(PREDECESSOR), true),
            (SAFE_MAX + 1, Some(PREDECESSOR), false),
        ] {
            let mut plan = fixture_plan();
            plan.record["generation"] = json!(generation);
            plan.record["supersedes"] = json!(supersedes);
            reencode(&mut plan);
            assert_eq!(
                validate(plan, &amount(), status).is_ok(),
                accepted,
                "generation {generation}, has predecessor: {}",
                supersedes.is_some()
            );
        }
    }
}

#[test]
fn a_visible_predecessor_binds_its_id_and_next_generation() {
    let predecessor = visible(row(MODULE, PREDECESSOR, 1));
    assert!(validate(fixture_plan(), &amount(), &predecessor).is_ok());
    for (status, error) in [
        (
            visible(row(MODULE, OTHER_ID, 1)),
            PlanChainError::Predecessor,
        ),
        (
            visible(row(MODULE, PREDECESSOR, 2)),
            PlanChainError::Predecessor,
        ),
        (
            visible(row(MODULE, PREDECESSOR, u64::MAX)),
            PlanChainError::Predecessor,
        ),
        (visible(row(MODULE, PLAN_ID, 1)), PlanChainError::VisibleId),
        (
            visible(row("unrelated", PLAN_ID, 1)),
            PlanChainError::VisibleId,
        ),
    ] {
        assert_eq!(
            validate(fixture_plan(), &amount(), &status).err(),
            Some(PlanError::Chain(error))
        );
    }
}

fn numeric_payload(token: &str) -> String {
    format!(r#"{{"set":{token}}}"#)
}

#[test]
fn numeric_intent_uses_only_the_canonical_wire_spelling() {
    for (canonical, alternates) in [
        ("12", ["12.0"].as_slice()),
        ("20", ["2e1"].as_slice()),
        ("0", ["-0", "0.0", "-0.0"].as_slice()),
        ("12.5", ["12.50"].as_slice()),
        ("0.1", ["0.1000000000000000055511151231257827"].as_slice()),
        ("1e-7", ["0.0000001"].as_slice()),
    ] {
        let action = |token| set(serde_json::from_str(token).unwrap());
        let payload = numeric_payload(canonical);
        for intent in std::iter::once(canonical).chain(alternates.iter().copied()) {
            assert!(
                validate(with_payload(payload.as_bytes()), &action(intent), &absent()).is_ok(),
                "{intent} must accept canonical token {canonical}"
            );
        }
        for noncanonical in alternates {
            assert_eq!(
                validate(
                    with_payload(numeric_payload(noncanonical).as_bytes()),
                    &action(canonical),
                    &absent(),
                )
                .err(),
                Some(PlanError::PayloadMismatch),
                "{canonical} must reject noncanonical token {noncanonical}"
            );
        }
    }
}

#[test]
fn nested_objects_bind_the_whole_unit_in_canonical_order() {
    let intended_first = set(serde_json::from_str(r#"{"z":1,"a":{"y":12.0,"b":0}}"#).unwrap());
    let intended_second = set(json!({"a":{"b":0,"y":12},"z":1}));
    let canonical = br#"{"set":{"a":{"b":0,"y":12},"z":1}}"#;
    for edit in [&intended_first, &intended_second] {
        assert!(validate(with_payload(canonical), edit, &absent()).is_ok());
        for wrong in [
            br#"{"set":{"a":{"y":12,"b":0},"z":1}}"#.as_slice(),
            br#"{"set":{"a":{"b":0,"y":12}}}"#,
        ] {
            assert_eq!(
                validate(with_payload(wrong), edit, &absent()).err(),
                Some(PlanError::PayloadMismatch)
            );
        }
    }
}

#[test]
fn the_decoded_payload_limit_counts_the_wrapper() {
    for (size, accepted) in [(65_536, true), (65_537, false)] {
        let value = "x".repeat(size - br#"{"set":""}"#.len());
        let payload = format!(r#"{{"set":"{value}"}}"#);
        assert_eq!(payload.len(), size);
        let expected = if accepted {
            None
        } else {
            Some(PlanError::PayloadTooLarge)
        };
        assert_eq!(
            validate(
                with_payload(payload.as_bytes()),
                &set(json!(value)),
                &absent()
            )
            .err(),
            expected,
            "decoded byte count: {size}"
        );
    }
}

#[test]
fn container_limit_is_depth_including_the_payload_root_not_total_count() {
    let nested = |n| (0..n).fold(Value::Null, |value, _| Value::Array(vec![value]));
    let payload = |n| format!(r#"{{"set":{}null{}}}"#, "[".repeat(n), "]".repeat(n));
    let edge = with_payload(payload(126).as_bytes());
    assert!(validate(edge.clone(), &set(nested(126)), &absent()).is_ok());
    assert_eq!(
        validate(edge, &set(nested(127)), &absent()).err(),
        Some(PlanError::InvalidIntent)
    );
    assert!(
        validate(
            with_payload(payload(127).as_bytes()),
            &set(nested(127)),
            &absent()
        )
        .is_err()
    );

    let wide = vec![vec![json!({"value": 0})]; 512];
    let payload = serde_jcs::to_vec(&json!({"set": wide})).unwrap();
    assert!(validate(with_payload(&payload), &set(json!(wide)), &absent()).is_ok());
}

#[test]
fn safe_integer_bound_applies_to_integral_floats_and_nested_values() {
    for n in [SAFE_MAX, -SAFE_MAX] {
        let payload = format!(r#"{{"set":{{"items":[{n}]}}}}"#);
        for value in [json!(n), json!(n as f64)] {
            assert!(
                validate(
                    with_payload(payload.as_bytes()),
                    &set(json!({"items": [value]})),
                    &absent(),
                )
                .is_ok()
            );
        }
    }
    for n in [SAFE_MAX + 1, -(SAFE_MAX + 1)] {
        let payload = format!(r#"{{"set":{{"items":[{n}]}}}}"#);
        for value in [json!(n), json!(n as f64)] {
            assert_eq!(
                validate(
                    with_payload(payload.as_bytes()),
                    &set(json!({"items": [value]})),
                    &absent(),
                )
                .err(),
                Some(PlanError::InvalidIntent)
            );
        }
    }
}

use alfonso_core::wire::Request;
use alfonso_core::wire::setting_status::{
    Error, RecordKey, RecordSet, SettingRecords, Snapshot, TargetState,
};
use serde_json::{Value, json};
use subc_control::config::{ConfigControlResponse, ConfigFleetSubject};
use subc_protocol::RouteTarget;

/// A fleet plan is a single setting to publish, not a local plan to Apply.
/// Exercise the client types without opening a connection to a daemon.
#[test]
fn one_shared_edit_matches_the_daemon_plan_and_uses_the_fleet_client() {
    use alfonso_core::wire::settings::{Edit, EditAction, plan_request};
    use std::collections::BTreeMap;
    use subc_client_rs::{CallError, SubcConsumer};
    use subc_control::config::{ConfigEdit, ConfigFleetPlan};

    fn check_plan<F: Future<Output = Result<ConfigFleetPlan, CallError>>>(
        _: impl FnOnce(&'static SubcConsumer, BTreeMap<String, u64>, ConfigEdit) -> F,
    ) {
    }
    fn check_status<F: Future<Output = Result<Vec<ConfigFleetSubject>, CallError>>>(
        _: impl FnOnce(&'static SubcConsumer, Option<String>) -> F,
    ) {
    }
    check_plan(SubcConsumer::config_plan_fleet);
    check_status(SubcConsumer::config_fleet_status);

    let sample: Value = serde_json::from_str(include_str!(
        "../../../fixtures/config-settings-v1/fleet-plan.json"
    ))
    .unwrap();
    let edit = Edit {
        module_id: "spend".into(),
        layer: "fleet".into(),
        workspace_id: None,
        project_id: None,
        path: "/limit".into(),
        action: EditAction::Set(json!(12)),
    };
    let request = plan_request(&[edit], BTreeMap::from([("spend".into(), 3)]));
    assert_eq!(request, sample["request"]);
    // Both operations answer config.plan. A record for publication is not
    // the local review, which has a view and authorises config.apply.
    let local: Value = serde_json::from_str(include_str!(
        "../../../fixtures/config-settings-v1/plan-edit.json"
    ))
    .unwrap();
    assert_eq!(local["reply"]["op"], sample["reply"]["op"]);
    let local_plan = |reply: &Value| {
        alfonso_core::wire::settings::decode_plan(&serde_json::to_vec(reply).unwrap())
    };
    assert!(local_plan(&local["reply"]).is_ok());
    assert!(local_plan(&sample["reply"]).is_err());
    let shared_plan =
        |reply: &Value| ConfigFleetPlan::from_reply(&serde_json::to_vec(reply).unwrap());
    assert!(shared_plan(&local["reply"]).is_err());
    let shared = shared_plan(&sample["reply"]).unwrap();
    let returned = ConfigControlResponse::FleetPlan(shared);
    assert_eq!(serde_json::to_value(returned).unwrap(), sample["reply"]);
}

/// Verify that the shared record library reads the daemon's exact bytes and
/// prepares the same message the recorded approval signed.
#[test]
fn the_record_and_its_approval_agree_with_the_shared_library() {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use cortexkit_fleet_records::{Record, Signer, setting_subject_key, signing_input};
    use sha2::{Digest, Sha256};

    let plan: Value = serde_json::from_str(include_str!(
        "../../../fixtures/config-settings-v1/fleet-plan.json"
    ))
    .unwrap();
    let answers: Value = serde_json::from_str(include_str!(
        "../../../fixtures/fleet-setting-publish-v1.3/cases.json"
    ))
    .unwrap();
    let answer = &answers["cases"][13];
    assert_eq!(answer["name"], "daemon-plan-published");
    let params = &answer["request"]["params"];
    let reply = &plan["reply"];
    assert_eq!(params["record_b64url"], reply["record_b64url"]);
    let mut bytes = URL_SAFE_NO_PAD
        .decode(reply["record_b64url"].as_str().unwrap())
        .unwrap();
    let record = Record::decode(&bytes).unwrap();
    let Record::Setting(setting) = &record else {
        panic!("expected a shared setting");
    };
    assert_eq!(setting_subject_key(&setting.subject), reply["subject_key"]);
    assert_eq!(serde_json::to_value(&record).unwrap(), reply["record"]);
    assert_eq!(
        hex::encode(Sha256::digest(&bytes)),
        "7cd8dd8cd72d816e4c24afd10f4b485f92e9534ff1256d737b7ce3958c86646d"
    );
    let payload = serde_jcs::to_vec(&json!({"set":plan["request"]["edits"][0]["set"]})).unwrap();
    assert_eq!(hex::encode(Sha256::digest(&payload)), setting.value_digest);
    assert_eq!(URL_SAFE_NO_PAD.encode(payload), params["payload_b64url"]);
    let signer = Signer::Device {
        fingerprint: params["signer"].as_str().unwrap().into(),
    };
    // crates/approval-key/tests/setting_receipt.rs builds the message without
    // the record library and verifies the recorded signature over those bytes.
    assert_eq!(
        hex::encode(Sha256::digest(signing_input(&record, &signer))),
        "685dbd8a88cddadd92ef723d62d50b2fadb19d1d411f8698dc67152e33f94187"
    );
    bytes.push(b' ');
    assert!(Record::decode(&bytes).is_err());
}

/// A fleet payload is canonical JSON, even when the editor holds a float
/// or the order of the fields on screen differs from their wire order.
#[test]
fn a_shared_amount_uses_the_canonical_number_and_key_order() {
    for (number, expected) in [
        (12.0, "12"),
        (2e1, "20"),
        (-0.0, "0"),
        (12.50, "12.5"),
        (0.1, "0.1"),
        (1e-7, "1e-7"),
        (1e-6, "0.000001"),
    ] {
        let value = json!({"set":{"month_usd":1000, "day_usd":number}});
        let bytes = serde_jcs::to_vec(&value).unwrap();
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            format!(r#"{{"set":{{"day_usd":{expected},"month_usd":1000}}}}"#)
        );
    }
}

fn vectors() -> Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/fleet-record-status-v1.2/cases.json"
    ))
    .unwrap()
}

fn key(record: &Value) -> RecordKey {
    RecordKey::new(
        record["id"].as_str().unwrap(),
        record["digest"].as_str().unwrap(),
    )
    .unwrap()
}

fn keys(request: &Value) -> RecordSet {
    RecordSet::new(
        request["params"]["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(key)
            .collect(),
    )
    .unwrap()
}

fn assert_request((route, _, body): Request, expected: &Value) {
    assert_eq!(
        route,
        RouteTarget::ManagementSurface {
            module_id: "callosum".into()
        }
    );
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), *expected);
}

fn decode(keys: &RecordSet, reply: &Value) -> Snapshot {
    keys.decode(&serde_json::to_vec(reply).unwrap()).unwrap()
}

fn assert_snapshot(keys: &RecordSet, reply: &Value) -> Snapshot {
    let snapshot = decode(keys, reply);
    for record in reply["records"].as_array().unwrap() {
        let key = key(record);
        if !record["known"].as_bool().unwrap() {
            assert!(snapshot.record(&key).is_none());
            assert!(snapshot.setting(&key).is_none());
            continue;
        }
        let answer = snapshot.record(&key).unwrap();
        assert_eq!(Some(answer.kind.as_str()), record["kind"].as_str());
        assert_eq!(
            Some(answer.targets_complete),
            record["targets_complete"].as_bool()
        );
        assert_eq!(
            snapshot.setting(&key),
            (answer.kind == "fleet-setting/v1").then_some(answer)
        );
        let targets = record["targets"].as_array().unwrap();
        assert_eq!(answer.targets.len(), targets.len());
        for expected in targets {
            let target = &answer.targets[expected["machine_id"].as_str().unwrap()];
            let state = match expected["state"].as_str().unwrap() {
                "pending" => TargetState::Pending,
                "queued" => TargetState::Queued,
                "unconfirmed" => TargetState::Unconfirmed,
                "unverifiable" => TargetState::Unverifiable,
                "waiting" => TargetState::Waiting,
                "applied" => TargetState::Applied,
                "applied_overridden" => TargetState::AppliedOverridden,
                "refused" => TargetState::Refused,
                "superseded" => TargetState::Superseded,
                "removed" => TargetState::Removed,
                other => panic!("teach the test about recorded state {other}"),
            };
            assert_eq!(target.state, state);
            assert_eq!(target.reason.as_deref(), expected["reason"].as_str());
            assert_eq!(target.result_at_ms, expected["result_at_ms"].as_i64());
            assert_eq!(target.revision, expected["revision"].as_u64());
            assert_eq!(
                target.superseded_by.as_deref(),
                expected["superseded_by"].as_str()
            );
        }
    }
    snapshot
}

#[test]
fn setting_status_replays_v13_reads_and_watch_frames() {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../fixtures/fleet-record-status-v1.3-pretag/cases.json"
    ))
    .unwrap();
    let mut replies = 0;
    let mut errors = 0;
    let mut notices = 0;
    for case in vectors["cases"].as_array().unwrap() {
        if let Some(reply) = case.get("reply") {
            let keys = keys(&case["request"]);
            assert_request(keys.read_request(), &case["request"]);
            assert_snapshot(&keys, reply);
            replies += 1;
            if let Some(watch) = case.get("watch") {
                assert_request(keys.watch_request(), &watch["request"]);
                assert_snapshot(&keys, &watch["notice"]);
                notices += 1;
            }
        } else {
            assert!(case["error"]["code"].is_string(), "{}", case["name"]);
            errors += 1;
        }
    }
    let watch = &vectors["watch"];
    let watch_keys = keys(&watch["request"]);
    assert_request(watch_keys.watch_request(), &watch["request"]);
    for notice in watch["notices"].as_array().unwrap() {
        assert_snapshot(&watch_keys, notice);
        notices += 1;
    }
    assert_eq!(errors, 4);
    assert!(replies >= 30 && notices >= 7);
}

#[test]
fn setting_status_reads_all_recorded_shapes_and_joins_only_the_exact_setting() {
    let mut replies = 0;
    let mut settings = 0;
    for case in vectors()["cases"].as_array().unwrap() {
        let Some(reply) = case.get("reply") else {
            continue;
        };
        replies += 1;
        let keys = keys(&case["request"]);
        assert_request(keys.read_request(), &case["request"]);
        let snapshot = assert_snapshot(&keys, reply);
        let key = key(&case["request"]["params"]["records"][0]);
        if case["name"] == "verified_superseded" {
            settings += 1;
            let answer = snapshot.setting(&key).unwrap();
            assert!(!answer.targets_complete);
            assert_eq!(answer.targets[&machine(11)].state, TargetState::Superseded);
            assert_eq!(
                answer.targets[&machine(11)].superseded_by.as_deref(),
                Some(machine(13).as_str())
            );
            let wrong_id = RecordKey::new(machine(99), key.digest()).unwrap();
            let wrong_digest = RecordKey::new(key.id(), "a".repeat(64)).unwrap();
            assert!(snapshot.setting(&wrong_id).is_none());
            assert!(snapshot.setting(&wrong_digest).is_none());
        } else if case["name"].as_str().unwrap().starts_with("setting_") {
            settings += 1;
            let answer = snapshot.setting(&key).unwrap();
            assert!(!answer.targets_complete);
            assert_eq!(answer.targets.len(), 1);
            let target = &answer.targets[&machine(10)];
            let (state, reason) = match case["name"].as_str().unwrap() {
                "setting_applied" => (TargetState::Applied, None),
                "setting_applied_overridden" => (TargetState::AppliedOverridden, None),
                "setting_waiting" => (TargetState::Waiting, Some("guard_unavailable")),
                "setting_refused" => (TargetState::Refused, Some("value_invalid")),
                "setting_superseded" => (TargetState::Superseded, None),
                "setting_generation_conflict" => {
                    (TargetState::Superseded, Some("generation_conflict"))
                }
                other => panic!("unknown setting example: {other}"),
            };
            assert_eq!(target.state, state);
            assert_eq!(target.reason.as_deref(), reason);
            // Unlike the hub, the daemon does not name a replacement record.
            assert!(target.superseded_by.is_none());
        } else {
            assert!(snapshot.setting(&key).is_none(), "{}", case["name"]);
        }
    }
    assert_eq!((replies, settings), (26, 7));
}

#[test]
fn setting_status_refusals_do_not_become_snapshots() {
    let mut refusals = 0;
    let requested = RecordSet::new(vec![sample_key(1)]).unwrap();
    for case in vectors()["cases"].as_array().unwrap() {
        let Some(error) = case.get("error") else {
            continue;
        };
        refusals += 1;
        let records = case["request"]["params"]["records"].as_array().unwrap();
        let read = || {
            RecordKey::new(
                records[0]["id"].as_str().unwrap(),
                records[0]["digest"].as_str().unwrap(),
            )
        };
        match case["name"].as_str().unwrap() {
            "too_many_records" => {
                assert_eq!(records.len(), 65);
                assert!(RecordSet::new(records.iter().map(key).collect()).is_err());
            }
            "bad_id" | "bad_digest" => assert!(read().is_err()),
            "unauthorized_caller" => {
                assert_eq!(error["code"], "fed_not_authorized");
                assert_request(keys(&case["request"]).read_request(), &case["request"]);
            }
            other => panic!("unhandled refusal {other}"),
        }
        for body in [error.clone(), json!({"error": error})] {
            assert!(
                requested
                    .decode(&serde_json::to_vec(&body).unwrap())
                    .is_err()
            );
        }
    }
    assert_eq!(refusals, 4);
}

#[test]
fn setting_status_watch_uses_a_full_snapshot_on_open_and_each_emission() {
    let vectors = vectors();
    let watch = &vectors["watch"];
    let keys = keys(&watch["request"]);
    assert_request(keys.watch_request(), &watch["request"]);
    let key = key(&watch["request"]["params"]["records"][0]);
    let notices = watch["notices"].as_array().unwrap();
    assert_eq!(notices.len(), 2);
    for (frame, state) in notices
        .iter()
        .zip([TargetState::Pending, TargetState::Queued])
    {
        let snapshot = assert_snapshot(&keys, frame);
        assert_eq!(
            snapshot.record(&key).unwrap().targets[&machine(10)].state,
            state
        );
    }
}

fn machine(n: u8) -> String {
    format!("{n:032x}")
}

fn sample_key(n: u8) -> RecordKey {
    RecordKey::new(machine(n), "a".repeat(64)).unwrap()
}

fn unknown(key: &RecordKey) -> Value {
    json!({"id": key.id(), "digest": key.digest(), "known": false})
}

fn setting(key: &RecordKey, complete: bool, targets: Value) -> Value {
    json!({
        "id": key.id(), "digest": key.digest(), "known": true, "kind": "fleet-setting/v1",
        "targets_complete": complete, "targets": targets,
    })
}

fn status_rows(record: &Value) -> Vec<ConfigFleetSubject> {
    let ConfigControlResponse::FleetStatus { subjects } =
        serde_json::from_value(record["reply"].clone()).unwrap()
    else {
        panic!("expected a fleet status reply")
    };
    subjects
}

fn saved_status() -> Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/config-settings-v1/fleet-status.json"
    ))
    .unwrap()
}

#[test]
fn a_local_override_keeps_the_original_record_and_a_child_cannot_stand_for_its_group() {
    let mut record: Value = serde_json::from_str(include_str!(
        "../../../fixtures/config-settings-v1/fleet-map-c-clear-project-status.json"
    ))
    .unwrap();
    let project = "/spend_limits/project";
    let original = status_rows(&record);
    let current = SettingRecords::from_status(&original, "demo", project)
        .unwrap()
        .unwrap();
    let key = current.accepted.unwrap();
    assert_eq!(key.id(), "44444444444444444444444444444444");
    assert_eq!(
        key.digest(),
        "5416bf1f5b5987bcdba967560f626cac99cd58c52b48e79137bd7b24bbbaafe7"
    );
    assert!(current.pending.is_none());
    for (module, path) in [
        ("demo", "/spend_limits/project/team/amount"),
        ("other", project),
    ] {
        assert_eq!(
            SettingRecords::from_status(&original, module, path).unwrap(),
            None
        );
    }
    let rows = record["reply"]["subjects"].as_array_mut().unwrap();
    rows.reverse();
    let other = rows.iter_mut().find(|r| r["pointer"] != project).unwrap();
    other["record_id"] = json!(key.id());
    assert!(matches!(
        SettingRecords::from_status(&status_rows(&record), "demo", project),
        Err(Error::RepeatedId)
    ));
}

#[test]
fn a_first_refused_or_waiting_record_is_not_an_applied_value() {
    for (state, reason) in [
        ("waiting", "guard_unavailable"),
        ("refused", "value_invalid"),
    ] {
        let mut record = saved_status();
        let row = &mut record["reply"]["subjects"][0];
        row.as_object_mut().unwrap().remove("pending");
        row["state"] = json!(state);
        row["reason"] = json!(reason);
        let records = SettingRecords::from_status(&status_rows(&record), "a", "/limit")
            .unwrap()
            .unwrap();
        assert!(records.accepted.is_none());
        assert_eq!(
            records.pending.unwrap().id(),
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
    }
}

#[test]
fn concurrent_plans_from_one_base_are_ranked_by_generation_then_record_id() {
    let mut record = saved_status();
    let read = |r: &Value| SettingRecords::from_status(&status_rows(r), "a", "/limit");
    let original = read(&record).unwrap().unwrap();
    assert!(original.accepted.as_ref().unwrap().id() < original.pending.as_ref().unwrap().id());

    // Both devices planned from the same base. The later id can be waiting
    // or refused without replacing the accepted amount.
    record["reply"]["subjects"][0]["pending"]["generation"] = json!(1);
    for (state, reason) in [
        ("refused", "value_invalid"),
        ("waiting", "guard_unavailable"),
    ] {
        let pending = &mut record["reply"]["subjects"][0]["pending"];
        pending["state"] = json!(state);
        pending["reason"] = json!(reason);
        assert_eq!(read(&record).unwrap().unwrap(), original, "{state}");
    }

    for id in ["a".repeat(32), "9".repeat(32), "B".repeat(32)] {
        record["reply"]["subjects"][0]["pending"]["record_id"] = json!(id);
        assert!(read(&record).is_err(), "{id}");
    }
    // The id is only a tie-breaker, never a replacement for the generation.
    let row = &mut record["reply"]["subjects"][0];
    row["pending"]["record_id"] = json!("9".repeat(32));
    row["pending"]["generation"] = json!(2);
    assert_eq!(
        read(&record).unwrap().unwrap().pending.unwrap().id(),
        "9".repeat(32)
    );
    record["reply"]["subjects"][0]["generation"] = json!(3);
    record["reply"]["subjects"][0]["pending"]["record_id"] = json!("f".repeat(32));
    assert!(read(&record).is_err());
}

#[test]
fn damaged_or_ambiguous_status_never_borrows_another_records_result() {
    for (field, value) in [
        ("/reason", json!("schema_damaged")),
        ("/subject_key", json!("d10c599a926e27ee06f3cd2618c5178d")),
        ("/record_digest", Value::Null),
        ("/record_id", json!("")),
        (
            "/pending/record_id",
            json!("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        ),
        ("/pending/record_digest", Value::Null),
        ("/pending/generation", json!(0)),
        ("/pending/state", json!("applied")),
        ("/state", json!("superseded")),
    ] {
        let mut record = saved_status();
        let row = &mut record["reply"]["subjects"][0];
        row["reason"] = Value::Null;
        *row.pointer_mut(field).unwrap() = value;
        assert!(
            SettingRecords::from_status(&status_rows(&record), "a", "/limit").is_err(),
            "{field}"
        );
    }
    let mut rows = status_rows(&saved_status());
    rows.extend(status_rows(&saved_status()));
    assert!(SettingRecords::from_status(&rows, "a", "/limit").is_err());
}

#[test]
fn setting_status_held_and_pending_keys_join_separately_and_old_targets_drop() {
    let config_status: Value = serde_json::from_str(include_str!(
        "../../../fixtures/config-settings-v1/fleet-status.json"
    ))
    .unwrap();
    let held = &config_status["reply"]["subjects"][0];
    let pending = &held["pending"];
    let read_key = |record: &Value| {
        RecordKey::new(
            record["record_id"].as_str().unwrap(),
            record["record_digest"].as_str().unwrap(),
        )
        .unwrap()
    };
    let held = read_key(held);
    let pending = read_key(pending);
    let records = SettingRecords::from_status(&status_rows(&config_status), "a", "/limit")
        .unwrap()
        .unwrap();
    assert_eq!(records.accepted.as_ref(), Some(&held));
    assert_eq!(records.pending.as_ref(), Some(&pending));
    let keys = records.request_keys().unwrap();
    let paired = machine(1);
    let local = machine(2);
    let other = machine(3);

    let held_row = setting(
        &held,
        true,
        json!([
            {"machine_id": paired, "state": "applied", "result_at_ms": 19, "revision": 4},
            {"machine_id": local, "state": "applied_overridden", "result_at_ms": 0, "revision": 0},
        ]),
    );
    let pending_row = setting(
        &pending,
        false,
        json!([
            {"machine_id": other, "state": "new-state", "reason": "new-reason"},
            {"machine_id": local, "state": "expired", "result_at_ms": 11, "revision": 1},
        ]),
    );
    let before = decode(&keys, &json!({"records": [pending_row, held_row]}));
    let held_answer = before.setting(&held).unwrap();
    assert!(held_answer.targets_complete);
    assert_eq!(held_answer.targets[&paired].state, TargetState::Applied);
    assert_eq!(held_answer.targets[&paired].result_at_ms, Some(19));
    assert_eq!(held_answer.targets[&paired].revision, Some(4));
    assert_eq!(
        held_answer.targets[&local].state,
        TargetState::AppliedOverridden
    );
    assert!(!held_answer.targets.contains_key(&other));
    let pending_answer = before.setting(&pending).unwrap();
    assert!(!pending_answer.targets_complete);
    assert!(!pending_answer.targets.contains_key(&paired));
    assert_eq!(pending_answer.targets[&local].state, TargetState::Expired);
    let future = &pending_answer.targets[&other];
    assert_eq!(
        future.state,
        TargetState::UnconfirmedReported("new-state".into())
    );
    assert_eq!(future.reason.as_deref(), Some("new-reason"));
    assert_eq!(
        (
            future.result_at_ms,
            future.revision,
            future.superseded_by.as_deref()
        ),
        (None, None, None)
    );

    let mut reversed_held = held_row.clone();
    reversed_held["targets"].as_array_mut().unwrap().reverse();
    assert_eq!(
        before,
        decode(&keys, &json!({"records": [reversed_held, pending_row]}))
    );

    // A pairing change can remove a previously verified target even when
    // another target is still present in the next full watch snapshot.
    let after_unpairing = setting(
        &held,
        false,
        json!([{"machine_id": local, "state": "pending"}]),
    );
    let after = decode(&keys, &json!({"records": [after_unpairing, pending_row]}));
    let answer = after.setting(&held).unwrap();
    assert!(!answer.targets_complete);
    assert!(!answer.targets.contains_key(&paired));
    assert_eq!(answer.targets[&local].state, TargetState::Pending);
    assert!(answer.targets[&local].result_at_ms.is_none());

    let only_pending_known = decode(&keys, &json!({"records": [unknown(&held), pending_row]}));
    assert!(only_pending_known.setting(&held).is_none());
    assert_eq!(
        only_pending_known.setting(&pending),
        before.setting(&pending)
    );
}

#[test]
fn setting_status_request_keys_are_checked_and_unambiguous() {
    let first = sample_key(1);
    for bad in [
        "A".repeat(32),
        "g".repeat(32),
        "a".repeat(31),
        "é".repeat(16),
    ] {
        assert!(matches!(
            RecordKey::new(bad, first.digest()),
            Err(Error::RecordId)
        ));
    }
    for bad in [
        "A".repeat(64),
        "g".repeat(64),
        "a".repeat(63),
        "é".repeat(32),
    ] {
        assert!(matches!(
            RecordKey::new(first.id(), bad),
            Err(Error::Digest)
        ));
    }
    assert!(matches!(RecordSet::new(vec![]), Err(Error::RequestCount)));
    assert!(matches!(
        RecordSet::new(vec![first.clone(); 2]),
        Err(Error::RepeatedId)
    ));
    let other_digest = RecordKey::new(first.id(), "b".repeat(64)).unwrap();
    assert!(matches!(
        RecordSet::new(vec![first, other_digest]),
        Err(Error::RepeatedId)
    ));

    let maximum: Vec<_> = (0..64).map(sample_key).collect();
    let keys = RecordSet::new(maximum.clone()).unwrap();
    let (_, _, body) = keys.read_request();
    let request: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(request["params"]["records"].as_array().unwrap().len(), 64);
    let replies: Vec<_> = maximum.iter().rev().map(unknown).collect();
    let snapshot = decode(&keys, &json!({"records": replies}));
    assert!(maximum.iter().all(|key| snapshot.record(key).is_none()));
}

#[test]
fn setting_status_rejects_missing_extra_repeated_and_wrong_record_keys() {
    let first = sample_key(1);
    let second = sample_key(2);
    let keys = RecordSet::new(vec![first.clone(), second.clone()]).unwrap();
    let extra = sample_key(3);
    let other_digest = RecordKey::new(first.id(), "b".repeat(64)).unwrap();
    for records in [
        vec![unknown(&first)],
        vec![unknown(&first), unknown(&second), unknown(&extra)],
        vec![unknown(&first), unknown(&first)],
        vec![unknown(&first), unknown(&other_digest)],
        vec![unknown(&other_digest), unknown(&second)],
        vec![unknown(&extra), unknown(&second)],
        vec![
            json!({"id": "invalid", "digest": first.digest(), "known": false}),
            unknown(&second),
        ],
        vec![
            json!({"id": first.id(), "digest": "A".repeat(64), "known": false}),
            unknown(&second),
        ],
    ] {
        assert!(
            keys.decode(&serde_json::to_vec(&json!({"records": records})).unwrap())
                .is_err(),
            "{records:?}"
        );
    }
}

#[test]
fn setting_status_rejects_bad_envelopes_record_fields_and_target_collisions() {
    let key = sample_key(1);
    let keys = RecordSet::new(vec![key.clone()]).unwrap();
    let target = json!({"machine_id": machine(2), "state": "pending"});
    let valid = json!({"records": [setting(&key, true, json!([target]))]});
    let mut cases = vec![
        Value::Null,
        json!({}),
        json!({"records": null}),
        json!({"result": valid}),
        json!({"records": valid["records"], "result": valid}),
        json!([valid["records"]]),
        json!({"records": [[key.id(), key.digest(), false]]}),
        json!({"records": [setting(&key, true, json!([target, target]))]}),
        json!({"records": [setting(&key, true, json!([{"machine_id": machine(2), "state": null}, target]))]}),
    ];
    for field in [
        "id",
        "digest",
        "known",
        "kind",
        "targets_complete",
        "targets",
    ] {
        let mut malformed = valid.clone();
        malformed["records"][0]
            .as_object_mut()
            .unwrap()
            .remove(field);
        cases.push(malformed);
    }
    for field in ["kind", "targets_complete", "targets"] {
        let mut malformed = unknown(&key);
        malformed[field] = valid["records"][0][field].clone();
        cases.push(json!({"records": [malformed]}));
    }
    let mut malformed = unknown(&key);
    malformed["targets"] = Value::Null;
    cases.push(json!({"records": [malformed]}));
    for body in cases {
        assert!(
            keys.decode(&serde_json::to_vec(&body).unwrap()).is_err(),
            "{body}"
        );
    }
}

#[test]
fn setting_status_drops_only_invalid_targets_and_marks_their_record_incomplete() {
    let first = sample_key(1);
    let second = sample_key(2);
    let keys = RecordSet::new(vec![first.clone(), second.clone()]).unwrap();
    let readable = json!({"machine_id": machine(3), "state": "queued"});
    let other = setting(&second, true, json!([]));
    let mut invalid = vec![
        Value::Null,
        json!([machine(2), "pending"]),
        json!({"machine_id": "bad-id", "state": "pending"}),
        json!({"machine_id": "A".repeat(32), "state": "pending"}),
        json!({"state": "pending"}),
        json!({"machine_id": machine(2)}),
        json!({"machine_id": machine(2), "state": 3}),
        json!({"machine_id": machine(2), "state": "waiting"}),
        json!({"machine_id": machine(2), "state": "unverifiable"}),
    ];
    let applied =
        json!({"machine_id": machine(2), "state": "applied", "result_at_ms": 5, "revision": 7});
    for (field, value) in [
        ("result_at_ms", json!(-1)),
        ("result_at_ms", json!(1.5)),
        ("result_at_ms", json!(9_007_199_254_740_992_i64)),
        ("result_at_ms", Value::Null),
        ("revision", json!(-1)),
        ("revision", json!(1.5)),
        ("revision", json!(9_007_199_254_740_992_u64)),
        ("revision", Value::Null),
        ("reason", json!(true)),
        ("reason", Value::Null),
        ("reason", json!("guard_unavailable")),
        ("superseded_by", json!(machine(4))),
    ] {
        let mut target = applied.clone();
        target[field] = value;
        invalid.push(target);
    }
    for state in ["queued", "pending", "unconfirmed", "unverifiable"] {
        let mut target = applied.clone();
        target["state"] = json!(state);
        if state == "unverifiable" {
            target["reason"] = json!("not_paired");
        }
        invalid.push(target);
    }
    for state in [
        "applied",
        "applied_overridden",
        "refused",
        "expired",
        "removed",
        "superseded",
    ] {
        invalid.push(json!({"machine_id": machine(2), "state": state}));
    }
    for field in ["result_at_ms", "revision"] {
        let mut target = applied.clone();
        target.as_object_mut().unwrap().remove(field);
        invalid.push(target);
    }
    for replacement in [Value::Null, json!("not-hex"), json!("B".repeat(32))] {
        let mut target = applied.clone();
        target["state"] = json!("superseded");
        target["superseded_by"] = replacement;
        invalid.push(target);
    }
    for broken in invalid {
        let row = setting(&first, true, json!([broken, readable]));
        let snapshot = decode(&keys, &json!({"records": [row, other]}));
        let answer = snapshot.setting(&first).unwrap();
        assert!(!answer.targets_complete, "{broken}");
        assert_eq!(answer.targets.len(), 1, "{broken}");
        assert_eq!(answer.targets[&machine(3)].state, TargetState::Queued);
        assert!(snapshot.setting(&second).unwrap().targets_complete);
    }
}

#[test]
fn setting_status_preserves_result_bounds_omissions_and_unfamiliar_reasons() {
    let key = sample_key(1);
    let keys = RecordSet::new(vec![key.clone()]).unwrap();
    let max = 9_007_199_254_740_991_i64;
    let targets = json!([
        {"machine_id": machine(1), "state": "applied", "result_at_ms": 0, "revision": max},
        {"machine_id": machine(2), "state": "waiting", "reason": "guard_unavailable", "result_at_ms": max, "revision": 0},
        {"machine_id": machine(3), "state": "waiting", "reason": "signer_unknown"},
        {"machine_id": machine(4), "state": "waiting", "reason": "future-prerequisite"},
        {"machine_id": machine(5), "state": "unverifiable", "reason": "future-key-state"},
        {"machine_id": machine(6), "state": "superseded", "reason": "future-conflict", "result_at_ms": 3, "revision": 2, "superseded_by": machine(10)},
        {"machine_id": machine(7), "state": "superseded", "reason": "generation_conflict", "result_at_ms": 3, "revision": 2},
        {"machine_id": machine(8), "state": "refused", "reason": "opaque-refusal", "result_at_ms": 3, "revision": 2},
        {"machine_id": machine(9), "state": "refused", "result_at_ms": 3, "revision": 2},
    ]);
    let snapshot = decode(&keys, &json!({"records": [setting(&key, true, targets)]}));
    let answer = snapshot.setting(&key).unwrap();
    assert!(answer.targets_complete);
    assert_eq!(answer.targets.len(), 9);
    let get = |n| &answer.targets[&machine(n)];
    assert_eq!(
        (get(1).state.clone(), get(1).result_at_ms, get(1).revision),
        (TargetState::Applied, Some(0), Some(9_007_199_254_740_991))
    );
    assert_eq!(
        (get(2).state.clone(), get(2).result_at_ms, get(2).revision),
        (TargetState::Waiting, Some(max), Some(0))
    );
    assert_eq!(
        (get(3).state.clone(), get(3).result_at_ms, get(3).revision),
        (TargetState::Waiting, None, None)
    );
    assert_eq!(get(4).state, TargetState::Waiting);
    assert_eq!(get(4).reason.as_deref(), Some("future-prerequisite"));
    for (n, reported, reason) in [
        (5, "unverifiable", "future-key-state"),
        (6, "superseded", "future-conflict"),
    ] {
        assert_eq!(
            get(n).state,
            TargetState::UnconfirmedReported(reported.into())
        );
        assert_eq!(get(n).reason.as_deref(), Some(reason));
    }
    assert_eq!(get(6).superseded_by.as_deref(), Some(machine(10).as_str()));
    assert_eq!(get(7).state, TargetState::Superseded);
    assert!(get(7).superseded_by.is_none());
    assert_eq!(get(8).state, TargetState::Refused);
    assert_eq!(get(8).reason.as_deref(), Some("opaque-refusal"));
    assert_eq!(get(9).state, TargetState::Refused);
    assert!(get(9).reason.is_none());
}

#[test]
fn setting_status_rejects_duplicate_fields_before_looking_up_any_record() {
    let key = sample_key(1);
    let keys = RecordSet::new(vec![key.clone()]).unwrap();
    let reply = json!({"records": [setting(&key, true, json!([{"machine_id": machine(2), "state": "pending", "reason": "unknown-reason"}]))]}).to_string();
    for (once, twice) in [
        (r#"{"records":"#, r#"{"records":[],"records":"#),
        (r#""known":true"#, r#""known":false,"known":true"#),
        (
            r#""state":"pending"#,
            r#""state":"applied","state":"pending"#,
        ),
        (
            r#""reason":"unknown-reason"#,
            r#""reason":"old-reason","reason":"unknown-reason"#,
        ),
    ] {
        let malformed = reply.replacen(once, twice, 1);
        assert_ne!(malformed, reply);
        let Err(Error::Json(error)) = keys.decode(malformed.as_bytes()) else {
            panic!("expected a duplicate field error for {malformed}");
        };
        assert!(error.to_string().contains("duplicate field"), "{error}");
    }
}

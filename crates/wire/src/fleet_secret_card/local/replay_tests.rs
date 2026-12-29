//! Replay the vault's local approval route without contacting a real vault.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};

use super::replies::{Committed, committed};
use super::{Facts, Serving, review};
use crate::fleet_secret_card::samples::{DAY, card, day_record, record, recording, statement};
use crate::fleet_secret_card::{Refusal, allow_for_tests};
use crate::wire::vault_approval::Duration;
use crate::wire::vault_cards::home;
use crate::wire::vault_cards::{ConfirmationRefusal, secret_approve_request};

/// The recorded computer is not the vault member it hosts.
const MACHINE: &str = "0000000000000000000000000000000b";

fn cases() -> Vec<Value> {
    let data: Value =
        serde_json::from_str(fixture!("desktop-fleet-local-v1.1-pretag/cases.json")).unwrap();
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 9);
    cases.clone()
}

fn case<'a>(cases: &'a [Value], name: &str) -> &'a Value {
    cases
        .iter()
        .find(|case| case["case"] == name)
        .unwrap_or_else(|| panic!("no case {name}"))
}

fn decoded(encoded: &str) -> Value {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap()
}

/// The worker's `secret_use` card as Approvals on this computer would
/// serve it: the vault's recorded filing, its items byte for byte, in the
/// operator card of the served v1.9 local recording. The vault member
/// comes from the filing; the machine hosting it comes from the test rig.
fn served_worker_card(worker: &Value, filed: i64) -> Value {
    let filing = &worker["card"]["filing"];
    assert_eq!(filing["method"], "consent.request");
    let items = filing["params"]["secret_use"]["items"].clone();
    let statement = decoded(items[0]["statement_b64url"].as_str().unwrap());
    let fingerprint = statement["member_id"]
        .as_str()
        .unwrap()
        .strip_prefix("fed-computer:")
        .unwrap()
        .to_owned();
    let mut record = record("local-desktop-v4-get.json");
    record["elicitationId"] = worker["approval"]["vault_after"]["card"]["card_id"].clone();
    record["dedupKey"] = filing["params"]["dedup_key"].clone();
    record["kind"] = filing["params"]["kind"].clone();
    record["requesterLabel"] = filing["caller"].clone();
    record["expiresAtMs"] = statement["request_expires_at_ms"].clone();
    record["createdAtMs"] = json!(filed);
    record["subject"]["agentId"] = statement["agent_id"].clone();
    record["subject"]["headAgentId"] = statement["agent_id"].clone();
    record["secretUse"]["items"] = items;
    record["secretUse"]["computer"]["machine_id"] = json!(MACHINE);
    record["secretUse"]["computer"]["member_id"] = statement["member_id"].clone();
    record["secretUse"]["computer"]["short_id"] = json!(&fingerprint[..8]);
    record
}

/// The worker's card, allowed once on this computer: the review the app
/// draws from the vault's own filing, issued at the recorded time, makes
/// exactly the recorded `secret.approve` (the same envelope bytes and the
/// card's id as `card_ref`), the same request `secret_approve_request`
/// makes from that envelope, and the vault's recorded reply is a final
/// grant of that one request.
#[test]
fn the_vault_recording_of_a_worker_card_replays_as_one_local_commit() {
    let _on = allow_for_tests();
    let cases = cases();
    let worker = case(&cases, "worker-card");
    let recorded = &worker["approval"]["request"];
    assert_eq!(recorded["method"], "secret.approve");
    let envelope = decoded(recorded["params"]["envelope_b64url"].as_str().unwrap());
    let issued = envelope["issued_at_ms"].as_i64().unwrap();
    let fingerprint = envelope["device_fingerprint"].as_str().unwrap();
    assert_ne!(fingerprint, MACHINE);
    let card = card(&served_worker_card(worker, issued));
    assert_eq!(card.expires_at, Some(issued + 86_400_000));
    let home = home::decode(
        format!(r#"{{"result":{{"mode":"fleet","home":true,"home_member_id":null,"desktop_approval":{{"mode":"confirm","device_fingerprint":"{fingerprint}"}}}}}}"#)
            .as_bytes(),
    )
    .unwrap();
    let facts = Facts {
        machine: Some(MACHINE),
        collides: false,
        home: Some(&home),
        duration: Some(Duration::Once),
        serving: Serving {
            epoch: 1,
            list: 1,
            home: 1,
        },
    };
    let drawn = review(&card, &facts, issued).unwrap();
    let handoff = drawn.issue(issued).unwrap();
    let request = handoff.request();
    assert_eq!(request.op, crate::wire::Op::VaultSecretApprove);
    assert_eq!(request.params, recorded["params"]);
    assert_eq!(
        handoff.envelope_b64url(),
        recorded["params"]["envelope_b64url"]
    );
    assert_eq!(request.params["card_ref"], json!(card.id));
    let made = secret_approve_request(handoff.envelope_b64url(), &card.id).unwrap();
    assert_eq!(made.params, request.params);
    let reply = Ok(serde_json::to_vec(&worker["approval"]["reply"]).unwrap());
    assert_eq!(
        committed(request, handoff.review().request_id(), &reply, issued),
        Committed::Granted
    );
}

/// The head examples file grant cards, which this app doesn't allow this
/// way; only what the vault's commit replies prove is checked from them: a
/// check the person turned down cancels, each grant is final, and an
/// unsupported duration is a refusal of the one request.
#[test]
fn the_vault_recording_of_head_commits_reads_as_each_outcome() {
    let cases = cases();
    let person = Committed::Cancelled {
        refusal: ConfirmationRefusal::Declined {
            reason: "person",
            retry_after_ms: None,
        },
        retry_at_ms: None,
    };
    for (name, expected) in [
        ("declined", person),
        ("once-granted", Committed::Granted),
        ("closed-without-answer", Committed::Granted),
        ("session-granted", Committed::Granted),
        ("hour-refused", Committed::Refused),
        ("worker-card", Committed::Granted),
    ] {
        let approval = &case(&cases, name)["approval"];
        let params = &approval["request"]["params"];
        let envelope = params["envelope_b64url"].as_str().unwrap();
        let request =
            secret_approve_request(envelope, params["card_ref"].as_str().unwrap()).unwrap();
        assert_eq!(request.params, *params, "{name}");
        let request_id = decoded(envelope)["items"][0]["request_id"]
            .as_str()
            .unwrap()
            .to_owned();
        let reply = Ok(serde_json::to_vec(&approval["reply"]).unwrap());
        assert_eq!(
            committed(&request, &request_id, &reply, 1_766_000_000_000),
            expected,
            "{name}"
        );
    }
}

#[test]
fn the_recorded_day_card_issues_the_local_grant_from_the_press() {
    let _on = allow_for_tests();
    let cases = recording(DAY, "cases.json");
    for sample in cases["cases"].as_array().unwrap() {
        let record = day_record(sample);
        let card = card(&record);
        let member = record["secretUse"]["computer"]["member_id"]
            .as_str()
            .unwrap();
        let fingerprint = member.strip_prefix("fed-computer:").unwrap();
        let home = home::decode(
            &serde_json::to_vec(&json!({"result": {
                "mode": "fleet", "home": true, "home_member_id": null,
                "desktop_approval": {"mode": "confirm", "device_fingerprint": fingerprint}
            }}))
            .unwrap(),
        )
        .unwrap();
        let yes = sample["answer"]["at_ms"].as_i64().unwrap();
        let duration = Duration::parse(sample["answer"]["envelope"]["duration"].as_str().unwrap());
        let facts = Facts {
            machine: record["secretUse"]["computer"]["machine_id"].as_str(),
            collides: false,
            home: Some(&home),
            duration,
            serving: Serving {
                epoch: 1,
                list: 1,
                home: 1,
            },
        };
        let drawn = review(&card, &facts, sample["filing"]["at_ms"].as_i64().unwrap()).unwrap();
        let handoff = drawn.clone().issue(yes).unwrap();
        let envelope = decoded(handoff.envelope_b64url());
        assert_eq!(envelope["issued_at_ms"], yes);
        assert_eq!(
            envelope["grant_expires_at_ms"],
            sample["permission_expires_at_ms"]
        );
        assert_eq!(envelope["items"], sample["answer"]["envelope"]["items"]);
        let end = sample["statement"]["request_expires_at_ms"]
            .as_i64()
            .unwrap();
        assert!(drawn.clone().issue(end - 1).is_ok());
        assert!(matches!(drawn.issue(end), Err(Refusal::Deadline)));
    }
}

#[test]
fn recorded_ssh_sudo_deletion_and_signed_record_cards_keep_their_own_short_deadlines() {
    for name in ["local-v2-ssh-get.json", "local-v2-get.json"] {
        let record = record(name);
        let card = card(&record);
        let end = statement(&record)["request_expires_at_ms"]
            .as_i64()
            .unwrap();
        assert_eq!(card.expires_at, Some(end), "{name}");
        assert_eq!(end - card.created_at, 600_000, "{name}");
    }

    let cases = cases();
    let grant = case(&cases, "session-granted");
    let filing = &grant["card"]["filing"]["params"];
    assert_eq!(filing["kind"], "grant");
    let statement = decoded(filing["grant"]["local_statement_b64url"].as_str().unwrap());
    let envelope = decoded(
        grant["approval"]["request"]["params"]["envelope_b64url"]
            .as_str()
            .unwrap(),
    );
    assert_eq!(
        statement["request_expires_at_ms"].as_i64().unwrap()
            - envelope["issued_at_ms"].as_i64().unwrap(),
        600_000
    );

    let removals = recording("secret-fleet-readers-v1", "removals.json");
    let calls = removals[0]["calls"].as_array().unwrap();
    let delete = calls
        .iter()
        .find(|call| call["call"] == "phone-delete")
        .unwrap();
    let reply = &delete["steps"][0]["reply"];
    let statement = crate::wire::vault_approval::Statement {
        request_id: reply["request_id"].as_str().unwrap().into(),
        statement_b64url: reply["statement_b64url"].as_str().unwrap().into(),
    };
    let end = reply["expires_at_ms"].as_i64().unwrap();
    assert_eq!(
        crate::wire::vault_approval::delete_expires_at_ms(&[statement]),
        Some(end)
    );
    let answer = decoded(
        delete["steps"][1]["params"]["envelope_b64url"]
            .as_str()
            .unwrap(),
    );
    assert_eq!(answer["grant_expires_at_ms"], end);
    assert_eq!(end - answer["issued_at_ms"].as_i64().unwrap(), 599_999);
}

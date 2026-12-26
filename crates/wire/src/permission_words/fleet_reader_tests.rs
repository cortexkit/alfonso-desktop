//! The vault's recordings of fleet-mode permission cards
//! (`fixtures/secret-fleet-readers-v1`) through this app's permission
//! review: the secrets switch's re-approval cards (`switch-cards.json`) and
//! the signed grant row a flow's saved key gets in fleet mode
//! (`flow-requests.json`).
//!
//! The recordings hold what the vault filed, `consent.request` params,
//! while this app reads Approvals' served form, whose card Approvals renders
//! from the same record and payload. Each test therefore puts the recorded
//! record and payload, byte for byte, in a served card this app reads today
//! (`grant-card-secrets-v1.2`), with the card rendered by the same grant
//! library Approvals uses, and lets the real decoder check them.

use super::*;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::Utc;
use cingulate_grant::{GrantPayload, Name, Names, RecordFacts, render};
use serde_json::{Value, json};

use crate::grant_review::ReviewError;
use crate::wire::consent::{self, AnswerRequest};

const SWITCH: &str = fixture!("secret-fleet-readers-v1.1/switch-cards.json");
const FLOWS: &str = fixture!("secret-fleet-readers-v1/flow-requests.json");

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn decoded(encoded: &str) -> Value {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap()
}

/// A served card from `grant-card-secrets-v1.2` for `case`, as this desktop
/// reads it.
fn shell(case: &str) -> Value {
    let book = json_of(fixture!("grant-card-secrets-v1.2/cases.json"));
    book["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["case"] == case && one["approver"] == "local-desktop")
        .unwrap()["get"]["reply"]["result"]
        .clone()
}

/// `shell` carrying the recorded `grant` (its `record_b64url` and
/// `payload_b64url` unchanged), with the card Approvals would render for it.
/// Every computer the record names is named as a fleet computer.
fn served(shell: &Value, grant: &Value) -> Value {
    let record_b64url = grant["record_b64url"].as_str().unwrap();
    let payload_b64url = grant["payload_b64url"].as_str().unwrap();
    let record = decoded(record_b64url);
    let computers: Vec<String> = serde_json::from_value(record["computers"].clone()).unwrap();
    let payload_bytes = URL_SAFE_NO_PAD.decode(payload_b64url).unwrap();
    let payload = GrantPayload::decode(
        &payload_bytes,
        RecordFacts {
            id: record["id"].as_str().unwrap(),
            computers: &computers,
            payload_digest: record["payload_digest"].as_str().unwrap(),
            issued_at_ms: record["issued_at_ms"].as_i64().unwrap(),
        },
    )
    .unwrap();
    let mut names = Names::default();
    for id in &computers {
        names.computers.insert(
            id.clone(),
            Name {
                name: "Vault computer".into(),
                source: "fleet".into(),
            },
        );
    }
    let card = render(&payload, &names);
    let mut outer = shell.clone();
    outer["title"] = card.title.into();
    outer["grant"] = json!({
        "record_b64url": record_b64url,
        "payload_b64url": payload_b64url,
        "card": serde_json::to_value(&card).unwrap(),
    });
    let deliver_until = record["deliver_until_ms"].as_i64().unwrap();
    if outer["expiresAtMs"].as_i64().unwrap() > deliver_until {
        outer["expiresAtMs"] = deliver_until.into();
    }
    outer
}

fn methods(row: &Row) -> Vec<&str> {
    row.facts()
        .filter(|(fact, _)| fact.label == "Methods")
        .map(|(fact, _)| fact.value.as_ref())
        .collect()
}

/// Every permission the switch's cards carry, the batch's two and the
/// single card's one, decodes from its recorded record and payload and
/// shows as one row naming the Alfonso it is for, its secret and where the
/// secret is sent.
#[test]
fn each_recorded_switch_permission_decodes_and_shows_its_row() {
    let switch = json_of(SWITCH);
    let cases = switch.as_array().unwrap();
    assert_eq!(cases[0]["case"], "batch");
    assert_eq!(cases[1]["case"], "single-record");
    let mut grants: Vec<&Value> = cases[0]["params"]["grant"]["records"]
        .as_array()
        .unwrap()
        .iter()
        .collect();
    assert_eq!(grants.len(), 2);
    grants.push(&cases[1]["params"]["grant"]);
    let shell = shell("agent-secret");
    let mut ids = Vec::new();
    for (at, grant) in grants.into_iter().enumerate() {
        let record = decoded(grant["record_b64url"].as_str().unwrap());
        assert_eq!(
            record["computers"],
            json!(["0000000000000000000000000000000b"])
        );
        let review = GrantReview::decode(&served(&shell, grant))
            .unwrap_or_else(|error| panic!("permission {at}: {error:?}"));
        let view = project(Some(&review), &Utc).unwrap();
        assert_eq!(view.rows.len(), 1, "permission {at}");
        let row = &view.rows[0];
        assert_eq!(row.subject_kind, SubjectKind::Secret, "permission {at}");
        let holder =
            decoded(grant["payload_b64url"].as_str().unwrap())["rows"][0]["holder"]["agent_id"]
                .clone();
        assert!(
            row.heading.contains(holder.as_str().unwrap()),
            "{at}: {}",
            row.heading
        );
        let words: Vec<String> = row
            .facts()
            .map(|(fact, _)| format!("{}: {}", fact.label, fact.value))
            .collect();
        assert!(
            words.iter().any(|line| line.contains("review-key")),
            "{at}: {words:?}"
        );
        assert!(
            row.resource.as_ref().unwrap().value.contains("x.test"),
            "{at}: {}",
            row.resource.as_ref().unwrap().value
        );
        let id = decoded(grant["record_b64url"].as_str().unwrap())["id"].clone();
        assert!(!ids.contains(&id), "{at}: three separate permissions");
        ids.push(id);
    }
}

/// Holds back the switch's batch card: this app answers one permission per
/// card, so a card carrying `grant.records` is not a permission it can
/// review, and it neither signs nor sends an approval for any of them. Its
/// recorded single card is answered as any other permission card.
#[test]
fn the_switch_batch_card_is_not_one_this_app_can_approve() {
    let switch = json_of(SWITCH);
    let batch = &switch[0]["params"]["grant"];
    let mut outer = shell("agent-secret");
    outer["grant"] = batch.clone();
    assert_eq!(GrantReview::decode(&outer).err(), Some(ReviewError::Outer));
    let card = consent::card(&outer).unwrap();
    assert!(card.is_grant());
    assert!(card.grant_review().is_none());
    assert!(AnswerRequest::new(&card, "approve", Vec::new()).is_err());
}

/// In fleet mode a flow's saved key comes back from the vault as a signed
/// grant row, not a statement (`declared`, and the first half of
/// `mixed-flow-and-connection-batch`). Its permission row names the key
/// (a saved secret, or a stored Sign-ins & keys entry), the one method and
/// the destination before Approve.
#[test]
fn a_recorded_flow_grant_row_names_its_key_method_and_destination() {
    let flows = json_of(FLOWS);
    let grant_of = |case: &str| -> Value {
        flows
            .as_array()
            .unwrap()
            .iter()
            .find(|one| one["case"] == case)
            .unwrap()["calls"][0]["reply"]["grant"]
            .clone()
    };
    let shell = shell("flow-api-key");
    for (case, kind, named, host) in [
        (
            "declared",
            SubjectKind::Secret,
            "release-key",
            "api.example.test",
        ),
        (
            "mixed-flow-and-connection-batch",
            SubjectKind::Credential,
            "apikey:openai",
            "api.openai.com",
        ),
    ] {
        let review = GrantReview::decode(&served(&shell, &grant_of(case)))
            .unwrap_or_else(|error| panic!("{case}: {error:?}"));
        let view = project(Some(&review), &Utc).unwrap();
        assert_eq!(view.rows.len(), 1, "{case}");
        let row = &view.rows[0];
        assert_eq!(row.subject_kind, kind, "{case}");
        assert!(row.heading.contains(named), "{case}: {}", row.heading);
        assert!(
            row.resource.as_ref().unwrap().value.contains(host),
            "{case}: {}",
            row.resource.as_ref().unwrap().value
        );
        assert_eq!(methods(row), ["GET"], "{case}");
    }
}

/// A flow's binding is for Automations. The permission shown here comes
/// from the record, even when the binding names an extra method.
#[test]
fn flow_keys_display_only_the_methods_in_the_record() {
    let replies = json_of(fixture!("flow-approval-grant-replies-v1.1/cases.json"));
    let shell = shell("flow-api-key");
    let mut checked = 0;
    let mut mismatches = 0;
    for case in replies.as_array().unwrap() {
        for call in case["calls"].as_array().unwrap() {
            if call["form"] == "statement" {
                assert_eq!(case["case"], "saved-key-plus-connection");
                continue;
            }
            let reply = &call["reply"];
            let grant = &reply["grant"];
            let record = decoded(grant["record_b64url"].as_str().unwrap());
            assert_eq!(
                record["computers"],
                json!(["deadbeef200000000000000000000000"])
            );
            let review = GrantReview::decode(&served(&shell, grant)).unwrap();
            let view = project(Some(&review), &Utc).unwrap();
            assert_eq!(view.rows.len(), 1);
            let shown = methods(&view.rows[0]);
            if case["case"] == "binding-mismatch" {
                assert_eq!(reply["binding"]["methods"], json!(["GET", "POST"]));
                assert_eq!(shown, ["GET"]);
                mismatches += 1;
            } else if reply["binding"].get("methods").is_some() {
                assert_eq!(json!(shown), reply["binding"]["methods"]);
            } else {
                assert!(shown.is_empty());
            }
            checked += 1;
        }
    }
    assert_eq!((checked, mismatches), (5, 1));
}

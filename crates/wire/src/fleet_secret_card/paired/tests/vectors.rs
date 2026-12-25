use super::*;

use crate::fleet_secret_card::{Action, MOST_SAFE};
use crate::wire::vault_cards::fleet_statement;

const APPROVE: &str = fixture!("secret-fleet-readers-v1/approve-envelopes.json");
const ANSWERS: &str = fixture!("secret-fleet-readers-v1/card-answers.json");
const ACCEPTED: &str = fixture!("secret-use-envelope-v1.3/accepted-answer.json");
const ACCEPTED_OLD: &str = fixture!("secret-use-envelope-v1.2/accepted-answer.json");

fn named<'a>(cases: &'a Value, case: &str) -> &'a Value {
    cases
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["case"] == case)
        .unwrap()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn item(value: &Value) -> (&str, &str) {
    (text(&value["request_id"]), text(&value["statement_b64url"]))
}

fn served_item(recording: &Value) -> (&str, &str) {
    item(&recording["reply"]["result"]["elicitation"]["secretUse"]["items"][0])
}

fn rebuild(original: &Value, items: &[(&str, &str)]) -> Result<envelope::Envelope, Refusal> {
    let envelope = decode(original);
    envelope::Envelope::issue(
        items,
        Duration::parse(text(&envelope["duration"])).unwrap(),
        text(&envelope["device_fingerprint"]),
        envelope["issued_at_ms"].as_i64().unwrap(),
    )
}

fn compare(case: &str, original: &Value, items: &[(&str, &str)]) {
    let actual = rebuild(original, items).unwrap_or_else(|why| panic!("{case}: {why:?}"));
    assert!(
        actual.bytes() == BASE64.decode(text(original)).unwrap(),
        "{case}: canonical envelope bytes"
    );
}

#[test]
fn paired_canonical_builder_matches_the_recorded_envelope_bytes() {
    let answers = parse(ANSWERS);
    let once = named(&answers, "once-choice");
    compare(
        "once-choice",
        &once["answer"]["secret_use_envelope_b64url"],
        &[item(&once["card"]["secret_use"]["items"][0])],
    );

    let approve = parse(APPROVE);
    for label in ["once-granted", "session-granted"] {
        let row = named(&approve, label);
        let statement = text(&row["statements_b64url"][0]);
        let decoded = fleet_statement(statement).unwrap();
        compare(
            label,
            &row["call"]["params"]["envelope_b64url"],
            &[(&decoded.request_id, statement)],
        );
    }
    for (label, sample) in [
        ("paired v1.9", ALLOW),
        ("paired v1.7", OLD_ALLOW),
        ("accepted v1.3", ACCEPTED),
        ("accepted v1.2", ACCEPTED_OLD),
    ] {
        let recording = parse(sample);
        compare(
            label,
            &recording["params"]["envelope_b64url"],
            &[served_item(&recording)],
        );
    }
}

#[test]
fn historical_signed_samples_compare_original_statement_bytes_not_authority() {
    for sample in [
        fixture!("secret-use-fleet-statements-v1.4/v4-answer.json"),
        fixture!("secret-use-fleet-statements-v1.4/v4-flat-host-answer.json"),
        fixture!("secret-use-fleet-statements-v1.4/v4-flat-login-answer.json"),
        fixture!("secret-use-fleet-statements-v1.4/v4-flat-prefix-answer.json"),
        fixture!("secret-use-fleet-statements-v1.4/local-v2-answer.json"),
        fixture!("secret-use-fleet-statements-v1.4/local-v2-ssh-answer.json"),
    ] {
        let row = parse(sample);
        let receipt = &row["reply"]["result"]["elicitation"];
        assert_eq!(receipt["requesterLabel"], "reserved:aft");
        compare(
            "historical signed answer",
            &row["params"]["envelope_b64url"],
            &[served_item(&row)],
        );
        assert_eq!(
            receipt["secretUseAnswer"]["signature_b64url"],
            row["params"]["signature_b64url"]
        );
    }
}

#[test]
fn invalid_fingerprints_durations_and_expiries_are_not_reproduced() {
    for sample in [
        fixture!("secret-use-envelope-v1.3/fleet-answer-refusals.json"),
        fixture!("secret-use-envelope-v1.2/fleet-answer-refusals.json"),
        fixture!("secret-use-envelope-v1.1/fleet-answer-refusals.json"),
    ] {
        let recording = parse(sample);
        let items = [item(&recording["filing"]["secret_use"]["items"][0])];
        let cases = recording["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 6);
        for case in cases {
            let answer = &case["answer"];
            assert_eq!(
                answer["reply"]["error"]["code"],
                "elicitation_invalid_answer"
            );
            let recorded = &answer["params"]["envelope_b64url"];
            let actual = rebuild(recorded, &items);
            match text(&case["case"]) {
                "pairing-fingerprint" | "uppercase-fingerprint" => {
                    assert_eq!(actual.err(), Some(Refusal::Readiness))
                }
                "hour" | "permanent" => assert_eq!(actual.err(), Some(Refusal::Duration)),
                "once-expiry" | "session-expiry" => {
                    let mut expected = decode(recorded);
                    let issued = expected["issued_at_ms"].as_i64().unwrap();
                    let span = if expected["duration"] == "once" {
                        600_000
                    } else {
                        86_400_000
                    };
                    assert_ne!(expected["grant_expires_at_ms"], json!(issued + span));
                    expected["grant_expires_at_ms"] = json!(issued + span);
                    let built: Value = serde_json::from_slice(actual.unwrap().bytes()).unwrap();
                    assert_eq!(built, expected);
                }
                other => panic!("unexpected case: {other}"),
            }
        }
    }
}

#[test]
fn historical_invalid_shapes_and_mismatched_request_id_never_issue() {
    let cases = parse(APPROVE);
    for (label, refusal) in [
        ("hour-refused", Refusal::Duration),
        ("session-refused-local-program", Refusal::Duration),
        ("mode_changed", Refusal::Unreadable),
        ("mixed_mode", Refusal::Unreadable),
        ("wrong_computer", Refusal::Unreadable),
    ] {
        let row = named(&cases, label);
        let original = &row["call"]["params"]["envelope_b64url"];
        let value = decode(original);
        let items: Vec<_> = row["statements_b64url"]
            .as_array()
            .unwrap()
            .iter()
            .zip(value["items"].as_array().unwrap())
            .map(|(statement, item)| (text(&item["request_id"]), text(statement)))
            .collect();
        if label == "wrong_computer" {
            let id = fleet_statement(items[0].1).unwrap().request_id;
            assert_eq!(id, "01MA5TEA0PAP3E1W42PKPPEHH0");
            assert_eq!(items[0].0, "01HF7YAT000000000000000009");
            assert_eq!(
                value["items"][0]["statement_sha256"],
                hex::encode(Sha256::digest(BASE64.decode(items[0].1).unwrap()))
            );
        }
        assert_eq!(rebuild(original, &items).err(), Some(refusal), "{label}");
    }
    let recording = parse(ACCEPTED);
    assert_eq!(
        envelope::Envelope::issue(
            &[served_item(&recording)],
            Duration::Version,
            &"ab".repeat(32),
            NOW
        )
        .err(),
        Some(Refusal::Duration)
    );
}

#[test]
fn grant_expiry_may_outlast_the_card_but_not_the_largest_safe_integer() {
    let recording = parse(ACCEPTED);
    let (id, statement) = served_item(&recording);
    let mut statement: Value = serde_json::from_slice(&BASE64.decode(statement).unwrap()).unwrap();
    statement["request_expires_at_ms"] = json!(MOST_SAFE);
    let statement = BASE64.encode(serde_json::to_vec(&statement).unwrap());
    for (duration, span) in [(Duration::Once, 600_000), (Duration::Session, 86_400_000)] {
        let issue =
            |now| envelope::Envelope::issue(&[(id, &statement)], duration, &"ab".repeat(32), now);
        let actual: Value =
            serde_json::from_slice(issue(MOST_SAFE - span).unwrap().bytes()).unwrap();
        assert_eq!(actual["grant_expires_at_ms"], MOST_SAFE);
        assert_eq!(issue(MOST_SAFE - span + 1).err(), Some(Refusal::Deadline));
        assert_eq!(issue(-1).err(), Some(Refusal::Deadline));
    }
}

#[test]
fn pinned_vault_only_verdicts_are_not_local_builder_failures_or_receipts() {
    let approve = parse(APPROVE);
    for (label, code) in [
        ("once-refused-signature", "approval_invalid"),
        ("approval_key_unknown", "approval_key_unknown"),
        ("pairing_revoked-no-generation", "pairing_revoked"),
        ("pairing_revoked-re-paired", "pairing_revoked"),
        ("pairing_revoked-removed", "pairing_revoked"),
    ] {
        let row = named(&approve, label);
        let statement = text(&row["statements_b64url"][0]);
        let decoded = fleet_statement(statement).unwrap();
        compare(
            label,
            &row["call"]["params"]["envelope_b64url"],
            &[(&decoded.request_id, statement)],
        );
        let reply = &row["call"]["reply"];
        assert_eq!(
            reply["error"]["code"]
                .as_str()
                .or_else(|| reply["results"][0]["code"].as_str()),
            Some(code),
            "{label}"
        );
    }
    let answers = parse(ANSWERS);
    for label in [
        "session-choice",
        "session-refused-envelope-mismatch",
        "record-choice",
        "once-refused-signature",
    ] {
        let row = named(&answers, label);
        assert_eq!(row["card"]["kind"], "grant");
        assert!(Action::of(text(&row["answer"]["answered_choice_id"]), "grant").is_none());
    }
    let wrong_key = named(&answers, "once-refused-signature");
    assert_eq!(wrong_key["after"]["fresh_card"], true);
    assert_eq!(wrong_key["after"]["use"], "approval_required");
    let decline = named(&answers, "decline");
    assert_eq!(decline["answer"]["answered_choice_id"], "decline");
    assert!(
        decline["answer"]
            .get("secret_use_signature_b64url")
            .is_none()
    );
    assert_eq!(decline["card"]["kind"], "grant");
}

#[test]
fn producer_refuses_non_vault_filings_without_an_operator_card() {
    for vector in [
        fixture!("secret-use-fleet-statements-v1.9/aft-fleet-filing-refusal.json"),
        fixture!("secret-use-fleet-statements-v1.9/aft-fleet-local-v2-filing-refusal.json"),
        fixture!("secret-use-fleet-statements-v1.9/cerebellum-fleet-filing-refusal.json"),
    ] {
        let case = parse(vector);
        let call = &case["request"];
        assert_eq!(call["method"], "consent.request");
        assert_eq!(
            call["reply"]["error"]["code"],
            "elicitation_requester_refused"
        );
        assert!(call["reply"].get("result").is_none());
        assert!(call["reply"].get("elicitation").is_none());
    }
}

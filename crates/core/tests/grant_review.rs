use std::sync::Arc;

use alfonso_core::grant_review::{
    Decision, Effect, GrantReview, HolderKind, PayloadKind, ResourceKind, ReviewError,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const SERVED: &str = include_str!("../../../fixtures/grant-card-v2.3/cases.json");
const V1: &str = include_str!("../../../fixtures/grant-card-v1/cases.json");
const V21: &str = include_str!("../../../fixtures/grant-card-v2.1/cases.json");
const V1_PAYLOADS: &str = include_str!("../../../fixtures/grant-payload-v1/valid.json");

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn one_repository() -> Value {
    fixture(SERVED)["cases"][2]["get"]["reply"]["result"].take()
}

fn watch_cards(watch: &Value) -> Vec<&Value> {
    watch["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item.get("card"))
        .collect()
}

fn grouped_cards(case: &Value) -> Vec<&Value> {
    let listed = case["list"]["reply"]["result"]["records"]
        .as_array()
        .unwrap();
    let watched = watch_cards(&case["watch"]);
    assert_eq!(listed.len(), 1, "{} list", case["case"]);
    assert_eq!(watched.len(), 1, "{} watch", case["case"]);
    [&case["get"]["reply"]["result"]]
        .into_iter()
        .chain(listed)
        .chain(watched)
        .collect()
}

fn carrier_bytes(outer: &Value, member: &str) -> Vec<u8> {
    URL_SAFE_NO_PAD
        .decode(outer["grant"][member].as_str().unwrap())
        .unwrap()
}

fn checked(outer: &Value, kind: PayloadKind, rows: usize) -> Arc<GrantReview> {
    let review = GrantReview::decode(outer).expect("recorded grant card is reviewable");
    let card = review.records()[0].card();
    let served = &outer["grant"]["card"];
    assert_eq!(review.records()[0].payload_kind(), kind);
    assert_eq!(card.rows.len(), rows);
    assert_eq!(review.records()[0].row_facts().len(), rows);
    assert_eq!(card.expert.rows.len(), rows);
    // Compare all ordinary and expert facts with the producer's recorded values,
    // without calling the renderer or canonicalizer for the expected values.
    assert_eq!(&serde_json::to_value(card).unwrap(), served);
    let record: Value = serde_json::from_slice(&carrier_bytes(outer, "record_b64url")).unwrap();
    let digest = hex::encode(Sha256::digest(carrier_bytes(outer, "payload_b64url")));
    assert_eq!(record["payload_digest"], digest);
    assert_eq!(review.records()[0].payload_digest(), digest);
    assert_eq!(card.expert.grant_id, record["id"]);
    assert_eq!(
        review.issued_at_ms(),
        record["issued_at_ms"].as_i64().unwrap()
    );
    assert_eq!(
        review.deliver_until_ms(),
        record["deliver_until_ms"].as_i64().unwrap()
    );
    assert_eq!(
        review.expires_at_ms(),
        outer["expiresAtMs"].as_i64().unwrap()
    );
    review
}

#[test]
fn recorded_grouped_cards_keep_all_rows_and_ordered_group_facts() {
    let served = fixture(SERVED);
    for (index, (case_name, rows, grouped_rows, computers)) in [
        ("keep-existing-37-rows", 37, 37, 2),
        ("use-mixed", 2, 1, 2),
        ("use-one-repository", 1, 1, 1),
    ]
    .into_iter()
    .enumerate()
    {
        let case = &served["cases"][index];
        assert_eq!(case["case"], case_name);
        let cards = grouped_cards(case);
        assert_eq!(cards.len(), 3, "{case_name} results");
        for outer in cards {
            let review = checked(outer, PayloadKind::V2, rows);
            let card = review.records()[0].card();
            assert_eq!(card.computers.len(), computers);
            for (index, row) in card.rows.iter().enumerate() {
                let expected_groups = if index < grouped_rows {
                    &[
                        (Effect::Change, "Change"),
                        (Effect::Read, "Read"),
                        (Effect::Send, "Send"),
                    ][..]
                } else {
                    &[][..]
                };
                assert!(
                    row.groups
                        .iter()
                        .map(|g| (g.effect, g.label.as_str()))
                        .eq(expected_groups.iter().copied())
                );
                let facts = &review.records()[0].row_facts()[index];
                assert_eq!(facts.resource_kind, Some(ResourceKind::Repository));
                for effect in [Effect::Read, Effect::Change, Effect::Send] {
                    assert_eq!(
                        facts.group_prefix_len(effect),
                        usize::from(index < grouped_rows)
                    );
                }
            }
            match case_name {
                "keep-existing-37-rows" => {
                    assert_eq!(card.rows[36].subject.id, "github_app:20424");
                }
                "use-mixed" => {
                    assert_eq!(card.rows[0].reads, ["Read", "List checks on a commit"]);
                    assert_eq!(card.rows[1].reads, ["List checks on a commit"]);
                    assert_eq!(
                        card.expert.rows[1].actions[0].id,
                        "github.commit.check_runs"
                    );
                }
                "use-one-repository" => {
                    assert_eq!(
                        card.rows[0].resource.as_ref().unwrap().key,
                        "github:example-org/repo-00"
                    );
                }
                _ => unreachable!(),
            }
        }
    }
}

#[test]
fn recorded_actions_only_v1_is_a_whole_subject() {
    let served = fixture(SERVED);
    for case in &served["cases"].as_array().unwrap()[..3] {
        let cards = watch_cards(&case["old_watch"]);
        assert_eq!(cards.len(), 1, "{} actions-only results", case["case"]);
        for outer in cards {
            let review = checked(outer, PayloadKind::V1, 1);
            let card = review.records()[0].card();
            assert!(card.rows[0].resource.is_none());
            assert!(review.records()[0].row_facts()[0].resource_kind.is_none());
            assert!(card.rows[0].groups.is_empty());
            assert_eq!(card.rows[0].reads, ["List notes"]);
            assert_eq!(card.expert.rows[0].actions[0].id, "notes.list");
        }
    }
}

#[test]
fn older_records_do_not_name_the_payload_issuer() {
    let v1 = fixture(V1);
    for name in ["get", "get-name-read-refused", "get-name-read-timeout"] {
        assert_eq!(
            GrantReview::decode(&v1["cases"][name]["reply"]["result"]),
            Err(ReviewError::RecordIssuerMismatch),
            "{name}"
        );
    }
    let v21 = fixture(V21);
    let cases = v21["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 3);
    for case in cases {
        for outer in grouped_cards(case) {
            assert_eq!(
                GrantReview::decode(outer),
                Err(ReviewError::RecordIssuerMismatch)
            );
        }
    }
}

#[test]
fn valid_record_and_payload_are_not_a_review_for_a_different_guard() {
    let mut outer = one_repository();
    assert!(GrantReview::decode(&outer).is_ok());
    outer["requesterLabel"] = json!("reserved:plexus");
    assert_eq!(
        GrantReview::decode(&outer),
        Err(ReviewError::RequesterMismatch)
    );
}

fn refuses(outer: &Value, error: ReviewError, case: &str) {
    assert!(
        GrantReview::has_marker(outer),
        "{case}: lost the grant marker"
    );
    assert_eq!(GrantReview::decode(outer), Err(error), "{case}");
}

#[test]
fn grant_marker_survives_an_unreadable_or_misplaced_carrier() {
    let ordinary = json!({"kind": "consent"});
    assert!(!GrantReview::has_marker(&ordinary));
    refuses(&json!({"kind": "grant"}), ReviewError::Outer, "no carrier");
    for (name, carrier) in [
        ("present", one_repository()["grant"].take()),
        ("null", Value::Null),
        ("malformed", json!("not a grant")),
    ] {
        refuses(
            &json!({"kind": "consent", "grant": carrier}),
            ReviewError::Outer,
            name,
        );
    }
    let mut outer = one_repository();
    outer["result"] = Value::Null;
    refuses(&outer, ReviewError::Outer, "grant with a result member");
}

#[test]
fn raw_requester_label_not_display_name_identifies_the_guard() {
    let outer = one_repository();
    for (case, principal, shown_name) in [
        ("another requester", "reserved:broca", "Not the vault"),
        ("same display name", "agent:a", "Credential Vault"),
        ("missing reserved prefix", "claustrum", "Credential Vault"),
    ] {
        let mut bad = outer.clone();
        bad["requesterLabel"] = json!(principal);
        bad["requesterName"] = json!(shown_name);
        refuses(&bad, ReviewError::RequesterMismatch, case);
    }
    let mut bad = outer.clone();
    bad.as_object_mut().unwrap().remove("requesterLabel");
    refuses(&bad, ReviewError::RequesterMismatch, "missing requester");
    // Display text cannot establish the principal or alter the checked title.
    let mut other_text = outer.clone();
    other_text["requesterName"] = json!("Unverified display name");
    other_text["prompt"] = json!("Unverified summary");
    other_text["options"][0]["label"] = json!("Decline");
    let review = GrantReview::decode(&other_text).unwrap();
    assert_eq!(review, GrantReview::decode(&outer).unwrap());
}

#[test]
fn raw_choices_require_exact_ids_and_effects() {
    let outer = one_repository();
    let choices = outer["options"].as_array().unwrap();
    let extra = json!({"id": "later", "effect": "choose", "label": "Later"});
    for (case, options) in [
        ("extra choice", json!([choices[0], choices[1], extra])),
        ("missing Approve", json!([choices[1]])),
        ("missing Decline", json!([choices[0]])),
        ("repeated Approve", json!([choices[0], choices[0]])),
        (
            "wrong Approve effect",
            json!([{"id": "approve", "effect": "choose", "label": "Approve"}, choices[1]]),
        ),
        (
            "wrong Decline effect",
            json!([choices[0], {"id": "decline", "effect": "grant", "label": "Decline"}]),
        ),
        (
            "wrong Approve id",
            json!([{"id": "allow", "effect": "grant", "label": "Approve"}, choices[1]]),
        ),
        ("malformed choice", json!([null, choices[1]])),
        ("null choices", Value::Null),
    ] {
        let mut bad = outer.clone();
        bad["options"] = options;
        refuses(&bad, ReviewError::Outer, case);
    }
}

#[test]
fn raw_defaults_answer_deadline_and_identifiers_are_checked() {
    let outer = one_repository();
    for (key, value) in [
        ("default", json!("approve")),
        ("onExpiry", json!("allow")),
        ("expiresAtMs", json!(1_800_000_600_001_i64)),
        ("expiresAtMs", json!("1800000600000")),
        (
            "elicitationId",
            outer["grant"]["card"]["expert"]["grant_id"].clone(),
        ),
    ] {
        let mut bad = outer.clone();
        bad[key] = value;
        refuses(&bad, ReviewError::Outer, key);
    }
    for key in [
        "default",
        "onExpiry",
        "expiresAtMs",
        "options",
        "elicitationId",
    ] {
        let mut bad = outer.clone();
        bad.as_object_mut().unwrap().remove(key);
        refuses(&bad, ReviewError::Outer, key);
    }
}

/// The card is this app's own reading of the record.
fn card(outer: &Value) -> Value {
    let review = GrantReview::decode(outer).expect("the card can be reviewed");
    serde_json::to_value(review.records()[0].card()).unwrap()
}

/// The service's copy of the grant library can be older or newer than this
/// app's, and word or build its own reading in another way.
#[test]
fn the_service_reading_beside_a_record_neither_shows_nor_blocks() {
    let outer = one_repository();
    let own = card(&outer);
    for (field, value) in [
        ("/title", json!("Install this?")),
        ("/rows/0/sends", json!(["Nothing"])),
        ("/rows/0/new_member", json!({"of": "a later version"})),
        ("/expert", json!({})),
    ] {
        let mut other = outer.clone();
        let (parent, member) = field.rsplit_once('/').unwrap();
        other["grant"]["card"].pointer_mut(parent).unwrap()[member] = value;
        other["title"] = json!("Install this?");
        assert_eq!(card(&other), own, "{field}");
    }
    // Without any of it the names are missing, and the IDs stand.
    let mut bare = outer.clone();
    bare["grant"]["card"] = Value::Null;
    let bare = card(&bare);
    assert_eq!(
        bare["rows"][0]["holder"]["id"],
        own["rows"][0]["holder"]["id"]
    );
    assert_eq!(bare["computers"][0]["name_source"], "unknown");
}

fn set_record(outer: &mut Value, record: &Value) {
    let bytes = serde_json::to_vec(record).unwrap();
    outer["grant"]["record_b64url"] =
        json!(URL_SAFE_NO_PAD.encode(cingulate_grant::canonicalize(&bytes).unwrap()));
}

fn rebind_payload(outer: &mut Value, bytes: &[u8]) {
    let mut record: Value = serde_json::from_slice(&carrier_bytes(outer, "record_b64url")).unwrap();
    record["payload_digest"] = json!(hex::encode(Sha256::digest(bytes)));
    set_record(outer, &record);
    outer["grant"]["payload_b64url"] = json!(URL_SAFE_NO_PAD.encode(bytes));
}

#[test]
fn refuses_noncanonical_bytes_and_unbound_payload() {
    let outer = one_repository();
    let mut bad = outer.clone();
    let mut record = carrier_bytes(&outer, "record_b64url");
    record.push(b' ');
    bad["grant"]["record_b64url"] = json!(URL_SAFE_NO_PAD.encode(record));
    assert_eq!(GrantReview::decode(&bad), Err(ReviewError::Record));

    let mut bad = outer.clone();
    let mut payload = carrier_bytes(&outer, "payload_b64url");
    payload.push(b' ');
    rebind_payload(&mut bad, &payload);
    assert_eq!(GrantReview::decode(&bad), Err(ReviewError::Payload));

    let mut bad = outer.clone();
    let mut record: Value =
        serde_json::from_slice(&carrier_bytes(&outer, "record_b64url")).unwrap();
    record["payload_digest"] = json!("1".repeat(64));
    set_record(&mut bad, &record);
    assert_eq!(GrantReview::decode(&bad), Err(ReviewError::Payload));
}

#[test]
fn whole_subject_requires_absence_in_payload() {
    let served = fixture(SERVED);
    let outer = watch_cards(&served["cases"][0]["old_watch"])[0];
    let mut null = outer.clone();
    let mut payload: Value =
        serde_json::from_slice(&carrier_bytes(outer, "payload_b64url")).unwrap();
    payload["rows"][0]["resource"] = Value::Null;
    let bytes = cingulate_grant::canonicalize(&serde_json::to_vec(&payload).unwrap()).unwrap();
    rebind_payload(&mut null, &bytes);
    assert_eq!(GrantReview::decode(&null), Err(ReviewError::Payload));
}

// The renderer vectors are not operator cards. Put their independently recorded
// facts in a synthetic envelope with a permitted issuer on both sides.
fn vector_outer(vectors: &Value, case_name: &str, mode: &str) -> Value {
    let case = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == case_name)
        .unwrap();
    let rendering = case["renders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|render| render["mode"] == mode)
        .unwrap();
    let mut served = fixture(rendering["card_jcs"].as_str().unwrap());
    served["expert"]["issuer"] = json!("cerebellum");
    let mut payload = fixture(case["payload_utf8"].as_str().unwrap());
    payload["issuer"] = json!("cerebellum");
    let bytes = cingulate_grant::canonicalize(&serde_json::to_vec(&payload).unwrap()).unwrap();
    assert!(bytes.len() <= 65_536);

    let mut outer = json!({
        "elicitationId": "el_synthetic", "kind": "grant", "round": 0, "state": "pending",
        "requesterLabel": "reserved:cerebellum", "title": served["title"],
        "options": [
            {"id": "approve", "effect": "grant", "label": "Approve"},
            {"id": "decline", "effect": "decline", "label": "Decline"}
        ],
        "default": "decline", "onExpiry": "deny", "expiresAtMs": 19_000,
        "grant": {"card": served, "payload_b64url": URL_SAFE_NO_PAD.encode(&bytes)}
    });
    set_record(
        &mut outer,
        &json!({
            "kind": "fleet-grant/v1", "fleet_id": "12121212121212121212121212121212",
            "issuer": "cerebellum", "id": case["record"]["id"],
            "issued_at_ms": case["record"]["issued_at_ms"], "deliver_until_ms": 20_000,
            "computers": case["record"]["computers"], "payload_digest": hex::encode(Sha256::digest(&bytes))
        }),
    );
    outer
}

#[test]
fn checked_vectors_keep_every_holder_decision_and_lifetime() {
    use HolderKind::*;

    let vectors = fixture(V1_PAYLOADS);
    for (name, decision, duration, holders) in [
        ("vault-bot", Decision::Use, None, vec![Agent]),
        (
            "holder-subject-resource-kinds",
            Decision::InstallAndUse,
            Some(25_000),
            vec![Computer, Computer, Computer, Package, Project],
        ),
        ("64-rows", Decision::Install, None, vec![Computer; 64]),
    ] {
        let outer = vector_outer(&vectors, name, "full");
        let review = checked(&outer, PayloadKind::V1, holders.len());
        assert_eq!(review.records()[0].card().decision, decision, "{name}");
        assert_eq!(review.records()[0].card().expires_at_ms, duration, "{name}");
        assert!(
            review.records()[0]
                .row_facts()
                .iter()
                .map(|row| row.holder_kind)
                .eq(holders)
        );
        if name == "64-rows" {
            let rows = &review.records()[0].card().rows;
            assert_eq!(rows[0].subject.id, "package-00");
            assert_eq!(rows[63].subject.id, "package-63");
            assert!(rows.iter().all(|row| row.resource.is_none()));
        }
    }
    let served = fixture(SERVED);
    let existing = &served["cases"][0]["get"]["reply"]["result"];
    assert_eq!(
        checked(existing, PayloadKind::V2, 37).records()[0]
            .card()
            .decision,
        Decision::KeepExisting
    );
}

#[test]
fn distinct_actions_are_kept_even_when_their_text_matches_each_other_and_a_group() {
    let mut outer = one_repository();
    let mut payload =
        fixture(std::str::from_utf8(&carrier_bytes(&outer, "payload_b64url")).unwrap());
    let digest_a = "1".repeat(64);
    let digest_b = "2".repeat(64);
    payload["rows"][0]["actions"] = json!([
        {"id": "example.read_a", "definition_digest": digest_a, "effect": "read", "label": "Read"},
        {"id": "example.read_b", "definition_digest": digest_b, "effect": "read", "label": "Read"}
    ]);
    let bytes = cingulate_grant::canonicalize(&serde_json::to_vec(&payload).unwrap()).unwrap();
    rebind_payload(&mut outer, &bytes);

    let served = &mut outer["grant"]["card"];
    served["rows"][0]["reads"] = json!(["Read", "Read", "Read"]);
    served["expert"]["rows"][0]["actions"] = json!([
        {"id": "example.read_a", "definition_digest": digest_a},
        {"id": "example.read_b", "definition_digest": digest_b}
    ]);
    let review = checked(&outer, PayloadKind::V2, 1);
    let group_count = review.records()[0].row_facts()[0].group_prefix_len(Effect::Read);
    assert_eq!(group_count, 1);
    assert_eq!(
        review.records()[0].card().rows[0].reads[group_count..],
        ["Read", "Read"]
    );
    assert_eq!(review.records()[0].card().expert.rows[0].actions.len(), 2);
}

#[test]
fn answer_expiry_uses_the_injected_clock_not_delivery_or_permission_duration() {
    let vectors = fixture(V1_PAYLOADS);
    let outer = vector_outer(&vectors, "holder-subject-resource-kinds", "empty");
    assert_eq!(outer["state"], "pending");
    let review = checked(&outer, PayloadKind::V1, 5);
    assert_eq!(review.expires_at_ms(), 19_000);
    assert_eq!(review.deliver_until_ms(), 20_000);
    assert_eq!(review.records()[0].card().expires_at_ms, Some(25_000));
    assert!(!review.is_expired_at(18_999));
    assert!(review.is_expired_at(19_000));
    assert!(review.is_expired_at(19_001));
    assert_eq!(GrantReview::decode(&outer), Ok(review));
}

#[test]
fn checked_reader_preserves_the_recorded_lifetime_refreshes() {
    let served = fixture(SERVED);
    let cases = served["cases"].as_array().unwrap();
    let cases = &cases[cases.len() - 4..];
    let initial = &cases[0]["get"]["reply"]["result"];
    let initial_review = checked(initial, PayloadKind::V2, 1);
    let delivery = 1_800_000_600_000_i64;
    for (case, (name, ttl, answer_deadline)) in cases.iter().zip([
        ("lifetime-omitted", None, delivery),
        ("refresh-omitted", None, delivery),
        ("refresh-past-delivery", Some(599_001), delivery),
        ("refresh-within-delivery", Some(300_000), 1_800_000_301_000),
    ]) {
        assert_eq!(case["case"], name);
        assert_eq!(case["file"]["params"]["expires_in_ms"].as_i64(), ttl);
        let outer = &case["get"]["reply"]["result"];
        assert_eq!(outer["elicitationId"], initial["elicitationId"]);
        let review = checked(outer, PayloadKind::V2, 1);
        assert_eq!(review.expires_at_ms(), answer_deadline);
        assert_eq!(review.deliver_until_ms(), delivery);
        if name == "refresh-past-delivery" {
            let attempted = case["now_ms"].as_i64().unwrap() + ttl.unwrap();
            assert_eq!(attempted, delivery + 1);
            assert_eq!(
                case["file"]["reply"]["error"]["code"],
                "elicitation_invalid_request"
            );
            assert_eq!(outer, &cases[1]["get"]["reply"]["result"]);
            let mut bad = outer.clone();
            bad["expiresAtMs"] = json!(attempted);
            refuses(&bad, ReviewError::Outer, name);
        }
        if name == "refresh-within-delivery" {
            assert_ne!(review, initial_review);
            assert_eq!(
                review.records()[0].card(),
                initial_review.records()[0].card()
            );
        } else {
            assert_eq!(review, initial_review);
        }
    }
}

#[test]
fn verified_computer_ids_distinguish_same_name_computers() {
    let vectors = fixture(V1_PAYLOADS);
    let outer = vector_outer(&vectors, "vault-bot", "full");
    let review = checked(&outer, PayloadKind::V1, 1);
    let computers = &review.records()[0].card().computers;
    // The local computer has a paired name; the offline computer has only a
    // fleet-directory name. No online status or name is needed to keep it listed.
    let local = "deadbeef100000000000000000000000";
    let offline = "deadbeef200000000000000000000000";
    assert_eq!(computers.len(), 2);
    for (computer, (id, short, source)) in computers.iter().zip([
        (local, "deadbeef1", "paired"),
        (offline, "deadbeef2", "fleet"),
    ]) {
        assert_eq!(computer.machine_id, id);
        assert_eq!(computer.name, "Studio computer");
        assert_eq!(computer.short_id, short);
        assert_eq!(computer.name_source, source);
        assert!(computer.clash);
    }
    assert_eq!(review.this_computer_index(local), Some(0));
    assert_eq!(review.this_computer_index(offline), Some(1));
    for not_an_id in [
        "Studio computer",
        "deadbeef1",
        "DEADBEEF100000000000000000000000",
        "",
    ] {
        assert_eq!(review.this_computer_index(not_an_id), None, "{not_an_id}");
    }

    let unknown = vector_outer(&vectors, "vault-bot", "empty");
    let unknown = checked(&unknown, PayloadKind::V1, 1);
    assert_eq!(
        unknown.records()[0].card().computers[0].name,
        "Unknown computer ‹deadbeef1›"
    );
    assert_eq!(unknown.this_computer_index(local), Some(0));
}

#[test]
fn rendered_fallback_fixed_name_short_id_and_clash_are_not_lookup_inputs() {
    let vectors = fixture(V1_PAYLOADS);
    let outer = vector_outer(&vectors, "holder-subject-resource-kinds", "empty");
    for (field, value) in [
        ("/computers/0/name", json!("Invented computer")),
        ("/computers/0/short_id", json!("deadbeef")),
        ("/computers/0/clash", json!(true)),
        ("/rows/0/holder/name", json!("Another computer")),
        ("/rows/0/holder/name_source", json!("directory")),
        ("/rows/0/subject/name", json!("Invented catalog fallback")),
    ] {
        let mut bad = outer.clone();
        *bad["grant"]["card"].pointer_mut(field).unwrap() = value;
        assert_eq!(card(&bad), card(&outer), "{field}");
    }
}

#[test]
fn name_inputs_require_a_matching_id_a_computers_own_source_and_plain_text() {
    let vectors = fixture(V1_PAYLOADS);
    let outer = vector_outer(&vectors, "vault-bot", "full");
    // As if the service gave no name there.
    let nameless = |at: &str| {
        let mut outer = outer.clone();
        let named = outer["grant"]["card"].pointer_mut(at).unwrap();
        named.as_object_mut().unwrap().remove("name");
        card(&outer)
    };
    assert_ne!(nameless("/rows/0/holder"), card(&outer));
    for (field, value) in [
        ("/computers/0/name_source", json!("catalog")),
        (
            "/computers/0/machine_id",
            outer["grant"]["card"]["computers"][1]["machine_id"].clone(),
        ),
        ("/rows/0/holder/name_source", json!("")),
        ("/rows/0/holder/id", json!("another-agent")),
        ("/rows/0/subject/name_source", json!(null)),
        ("/rows/0/subject/id", json!("github_app:20419")),
    ] {
        let mut bad = outer.clone();
        *bad["grant"]["card"].pointer_mut(field).unwrap() = value;
        let (at, _) = field.rsplit_once('/').unwrap();
        assert_eq!(card(&bad), nameless(at), "{field}");
    }
    for (case, name) in [
        ("empty name", ""),
        ("untrimmed name", " Agent 1"),
        ("line break", "Agent\n1"),
        ("paragraph separator", "Agent\u{2029}1"),
        ("bidirectional override", "Agent\u{202e}1"),
    ] {
        let mut bad = outer.clone();
        bad["grant"]["card"]["rows"][0]["holder"]["name"] = json!(name);
        assert_eq!(card(&bad), nameless("/rows/0/holder"), "{case}");
    }

    // Who a name comes from is open text for everything but a computer.
    let mut other = outer.clone();
    other["grant"]["card"]["rows"][0]["holder"]["name_source"] = json!("payload");
    other["grant"]["card"]["rows"][0]["subject"]["name_source"] = json!("guard");
    checked(&other, PayloadKind::V1, 1);

    let mut literal = outer.clone();
    literal["grant"]["card"]["rows"][0]["subject"]["name"] = json!("<Demo> & [Docs]");
    let review = checked(&literal, PayloadKind::V1, 1);
    assert_eq!(
        review.records()[0].card().rows[0].subject.name,
        "<Demo> & [Docs]"
    );
    assert_eq!(
        review.records()[0].card().rows[0].subject.id,
        "github_app:20418"
    );
}

/// The card that asks to keep what the bots can do, and the one for a new
/// repository, as Approvals serves them with names: a Fonso's from its
/// directory and a bot's from the vault that asks.
#[test]
fn the_bot_cards_with_names_can_be_reviewed_and_say_them() {
    let named = fixture(include_str!(
        "../../../fixtures/bot-grants-served-v1/named-cards.json"
    ));
    for (at, case, rows, first) in [
        (0, "migration", 4, "example-org/demo"),
        (1, "proposal", 1, "example-org/new-repo"),
    ] {
        let one = &named["cases"][at];
        assert_eq!(one["case"], case);
        let review = checked(&one["get"]["reply"]["result"], PayloadKind::V2, rows);
        let row = &review.records()[0].card().rows[0];
        assert_eq!(row.holder.name, "Cedar");
        assert_eq!(row.subject.name, "example-one-alfonso");
        assert_eq!(row.subject.name_source, "guard");
        assert_eq!(row.resource.as_ref().unwrap().label, first);
    }
    // A Fonso that isn't in the directory stays under its ID.
    let review = checked(
        &named["cases"][0]["get"]["reply"]["result"],
        PayloadKind::V2,
        4,
    );
    assert_eq!(
        review.records()[0].card().rows[3].holder.name,
        "agent_example_c"
    );
}

/// The card that asks to keep what may use the saved keys and secrets
/// carries one grant each. A saved key has the name the vault gives it, and
/// a secret is always called by its ID.
#[test]
fn each_grant_of_the_named_secrets_card_can_be_reviewed() {
    let named = fixture(include_str!(
        "../../../fixtures/bot-grants-served-v1/named-cards.json"
    ));
    let outer = &named["cases"][2]["get"]["reply"]["result"];
    assert_eq!(named["cases"][2]["case"], "secrets-switch");
    let mut subjects = Vec::new();
    for grant in outer["grant"]["records"].as_array().unwrap() {
        let mut one = outer.clone();
        one["grant"] = grant.clone();
        let review = checked(&one, PayloadKind::V2, 1);
        subjects.push(review.records()[0].card().rows[0].subject.name.clone());
    }
    let mut expected = vec!["Secret review-key".to_owned(); 5];
    expected.push("OpenAI (example-team)".into());
    assert_eq!(subjects, expected);
}

#[test]
fn one_verified_key_goes_by_the_first_name_it_is_given() {
    let served = fixture(SERVED);
    let mut outer = served["cases"][0]["get"]["reply"]["result"].clone();
    let rows = outer["grant"]["card"]["rows"].as_array_mut().unwrap();
    let shared_id = rows[0]["holder"]["id"].clone();
    for (index, row) in rows.iter_mut().enumerate() {
        assert_eq!(row["holder"]["id"], shared_id);
        row["holder"]["name_source"] = json!("directory");
        row["holder"]["name"] = if index == 1 {
            json!("Other agent")
        } else {
            json!("Same agent")
        };
    }
    let review = GrantReview::decode(&outer).unwrap();
    assert!(
        review.records()[0]
            .card()
            .rows
            .iter()
            .all(|row| row.holder.name == "Same agent")
    );
}

#[test]
fn review_debug_does_not_expose_served_names_or_carrier_bytes() {
    let mut outer = one_repository();
    let served_computer = &mut outer["grant"]["card"]["computers"][0];
    served_computer["name"] = json!("Work Room Computer");
    served_computer["name_source"] = json!("paired");
    let review = checked(&outer, PayloadKind::V2, 1);
    assert_eq!(
        review.records()[0].card().computers[0].name,
        "Work Room Computer"
    );
    let debug = format!("{review:?}");
    assert!(!debug.contains("Work Room Computer"));
    for member in ["record_b64url", "payload_b64url"] {
        assert!(!debug.contains(outer["grant"][member].as_str().unwrap()));
    }
}

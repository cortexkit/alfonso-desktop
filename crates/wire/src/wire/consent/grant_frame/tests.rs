use super::*;
use crate::grant_review::{ReviewError, edit_fixture};
use crate::wire::consent::{AnswerRequest, card, card_from_bytes};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::json;

const NOW: i64 = 1_794_355_300_123;

fn cases() -> Value {
    serde_json::from_str(fixture!("bot-grants-served-v1/cases.json")).unwrap()
}

fn proposal() -> Value {
    cases()["cases"][0]["paired_desktop_get"]["reply"]["result"].take()
}

fn read(raw: &Value) -> Card {
    card_from_bytes(&serde_json::to_vec(raw).unwrap()).unwrap()
}

fn assert_no_answer(card: &Card) {
    assert!(card.pending_grant(&card.id, NOW).is_none());
    assert!(card.options.is_empty());
    assert!(AnswerRequest::new(card, "approve", vec![]).is_err());
    assert!(AnswerRequest::new(card, "decline", vec![]).is_err());
}

#[test]
fn checked_wire_identity_binds_the_map_key_and_public_fields() {
    let raw = proposal();
    let pending = read(&raw);
    let id = pending.id.as_str();
    let expiry = pending.expires_at.unwrap();
    assert!(matches!(
        pending.pending_grant(id, expiry - 1),
        Some(PendingGrant::Reviewed(review)) if Arc::ptr_eq(review, pending.signable().unwrap())
    ));
    assert!(pending.pending_grant(id, expiry).is_none());
    assert!(pending.pending_grant("reindexed", NOW).is_none());

    let mut different_id = pending.clone();
    different_id.id = "another".into();
    let mut different_kind = pending.clone();
    different_kind.kind = "consent".into();
    let mut different_expiry = pending.clone();
    different_expiry.expires_at = Some(expiry + 1);
    let mut missing_expiry = pending.clone();
    missing_expiry.expires_at = None;
    let mut different_state = pending.clone();
    different_state.state = "answered".into();
    for changed in [
        different_id,
        different_kind,
        different_expiry,
        missing_expiry,
        different_state,
    ] {
        assert!(changed.pending_grant(id, NOW).is_none());
    }

    let mut closed = raw.clone();
    closed["state"] = json!("answered");
    let mut closed = read(&closed);
    assert!(closed.has_positive_grant_identity());
    closed.state = "pending".into();
    assert_no_answer(&closed);
    let mut reopened = raw;
    reopened["round"] = json!(2);
    let mut reopened = read(&reopened);
    assert!(reopened.grant_review().is_some());
    reopened.round = 0;
    assert_no_answer(&reopened);
}

#[test]
fn fingerprint_uses_the_unwrapped_wire_bytes_not_the_public_projection() {
    let raw = proposal();
    let compact = serde_json::to_string(&raw).unwrap();
    let pretty = serde_json::to_string_pretty(&raw).unwrap();
    let one = card_from_bytes(compact.as_bytes()).unwrap();
    let wrapped = card_from_bytes(format!(r#"{{"result":{compact}}}"#).as_bytes()).unwrap();
    let two = card_from_bytes(pretty.as_bytes()).unwrap();
    assert_eq!(
        one.grant_frame_fingerprint(),
        wrapped.grant_frame_fingerprint()
    );
    assert_eq!(
        one.grant_frame_fingerprint(),
        Some(Sha256::digest(compact.as_bytes()).into())
    );
    assert_ne!(one.grant_frame_fingerprint(), two.grant_frame_fingerprint());
    assert_eq!(one.grant_review(), two.grant_review());
    assert_eq!(one.title, two.title);
    assert!(
        one.grant_carrier()
            .unwrap()
            .proves_equal(two.grant_carrier().unwrap())
    );
}

#[test]
fn only_positive_raw_grant_identity_can_support_a_status_match() {
    let mut bad = proposal();
    bad["grant"]["card"]["title"] = json!("A changed rendering");
    let reworded = read(&bad);
    assert!(reworded.has_positive_grant_identity());
    assert_eq!(reworded.grant_review(), read(&proposal()).grant_review());
    assert!(
        reworded
            .grant_carrier()
            .unwrap()
            .proves_equal(read(&proposal()).grant_carrier().unwrap())
    );

    bad["round"] = json!(0);
    assert!(read(&bad).has_positive_grant_identity());
    for (field, contradictory) in [
        ("kind", json!("consent")),
        ("result", json!({})),
        ("round", json!(1)),
    ] {
        let mut changed = bad.clone();
        changed[field] = contradictory;
        let changed = read(&changed);
        assert!(!changed.has_positive_grant_identity());
        assert_no_answer(&changed);
        assert!(
            changed
                .grant_carrier()
                .unwrap()
                .proves_equal(reworded.grant_carrier().unwrap())
        );
    }
    let fallback =
        read(&json!({"elicitationId": "fallback", "state": "pending", "kind": "consent"}));
    assert!(fallback.is_grant());
    assert!(!fallback.has_positive_grant_identity());
    assert_no_answer(&fallback);
    let value_only = card(&bad).unwrap();
    assert!(value_only.is_grant());
    assert!(!value_only.has_positive_grant_identity());
    assert!(value_only.grant_frame_fingerprint().is_none());
    assert_no_answer(&value_only);
}

#[test]
fn carrier_equality_is_private_shared_and_requires_both_bytes() {
    let raw = proposal();
    let original = read(&raw);
    let cloned = original.clone();
    let held = original.grant_carrier().unwrap();
    assert!(Arc::ptr_eq(held, cloned.grant_carrier().unwrap()));
    for field in ["record_b64url", "payload_b64url"] {
        let encoded = raw["grant"][field].as_str().unwrap();
        let mut bytes = URL_SAFE_NO_PAD.decode(encoded).unwrap();
        let debug = format!("{original:?}");
        assert!(!debug.contains(encoded));
        let byte_prefix = format!("{:?}", &bytes[..12]);
        assert!(!debug.contains(byte_prefix.trim_end_matches(']')));
        assert_eq!(
            format!("{:?}", original.grant.as_ref().unwrap()),
            "GrantFrame { .. }"
        );

        let mut changed = raw.clone();
        bytes[0] ^= 1;
        changed["grant"][field] = json!(URL_SAFE_NO_PAD.encode(bytes));
        let changed = read(&changed);
        assert!(changed.grant_review().is_none());
        let unequal = changed.grant_carrier().unwrap();
        assert!(unequal.proves_equal(unequal));
        assert!(!held.proves_equal(unequal));

        let mut missing = raw.clone();
        missing["grant"][field] = json!("impossible!");
        let missing = read(&missing);
        let unknown = missing.grant_carrier().unwrap();
        assert!(!unknown.proves_equal(unknown));
    }
}

fn assert_decline_only(raw: &Value, error: ReviewError) {
    assert_eq!(GrantReview::decode(raw), Err(error));
    let card = read(raw);
    let expiry = raw["expiresAtMs"].as_i64().unwrap();
    assert!(card.expires_at.is_none());
    assert!(matches!(
        card.pending_grant(&card.id, expiry - 1),
        Some(PendingGrant::DeclineOnly { deadline_ms }) if deadline_ms == expiry
    ));
    assert!(card.pending_grant(&card.id, expiry).is_none());
    assert!(card.grant_review().is_none());
    let mut card = card;
    card.expires_at = Some(expiry);
    assert_no_answer(&card);
}

#[test]
fn an_unreadable_grant_can_only_decline_with_the_entire_checked_envelope() {
    let mut raw = proposal();
    raw["grant"]["record_b64url"] = json!("broken!");
    assert_decline_only(&raw, ReviewError::Record);

    for (field, invalid) in [
        ("kind", json!("consent")),
        ("grant", Value::Null),
        ("result", json!({})),
        ("state", json!("answered")),
        ("round", json!(1)),
        ("requesterLabel", json!("reserved:cerebellum")),
        ("default", json!("approve")),
        ("onExpiry", json!("allow")),
        ("expiresAtMs", Value::Null),
        ("expiresAtMs", json!(-1)),
        ("expiresAtMs", json!(1.5)),
        ("options", json!([])),
        (
            "options",
            json!([{"id": "decline", "effect": "grant"}, {"id": "decline", "effect": "decline"}]),
        ),
        (
            "options",
            json!([{"id": "approve", "effect": "allow"}, {"id": "decline", "effect": "decline"}]),
        ),
    ] {
        let mut bad = raw.clone();
        bad[field] = invalid;
        assert_no_answer(&read(&bad));
    }
    for field in ["elicitationId", "state", "round"] {
        let mut bad = raw.clone();
        bad[field] = Value::Null;
        assert!(card_from_bytes(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
    for field in ["record_b64url", "payload_b64url", "card"] {
        let mut bad = raw.clone();
        let carrier = bad["grant"].as_object_mut().unwrap();
        let removed = carrier.remove(field).unwrap();
        assert_no_answer(&read(&bad));
        bad["grant"]["unrelated"] = removed;
        assert_no_answer(&read(&bad));
    }
}

#[test]
fn duplicate_json_never_establishes_grant_identity_or_decline_evidence() {
    let raw = proposal();
    let original = read(&raw);
    let carrier = original.grant_carrier().unwrap();
    let raw = serde_json::to_string(&raw).unwrap();
    let duplicated = raw.replacen(
        r#""onExpiry":"deny""#,
        r#""onExpiry":"deny","onExpiry":"deny""#,
        1,
    );
    assert_ne!(raw, duplicated);
    let duplicate = card_from_bytes(duplicated.as_bytes()).unwrap();
    assert!(!duplicate.has_positive_grant_identity());
    assert_no_answer(&duplicate);
    assert!(duplicate.grant_carrier().unwrap().proves_equal(carrier));

    for (field, other) in [
        ("record_b64url", "payload_b64url"),
        ("payload_b64url", "record_b64url"),
    ] {
        let duplicated = raw.replacen(
            &format!(r#""{field}":"#),
            &format!(r#""{field}":null,"{field}":"#),
            1,
        );
        let duplicate = card_from_bytes(duplicated.as_bytes()).unwrap();
        assert!(!duplicate.has_positive_grant_identity());
        assert_no_answer(&duplicate);
        let evidence = duplicate.grant_carrier().unwrap();
        assert!(!evidence.proves_equal(evidence));
        // The unambiguous other member still participates in frame equality.
        let mut changed_other = serde_json::from_str::<Value>(&raw).unwrap();
        changed_other["grant"][field] = Value::Null;
        let missing = read(&changed_other);
        assert!(evidence == missing.grant_carrier().unwrap());
        changed_other["grant"][other] = json!("AA");
        assert!(evidence != read(&changed_other).grant_carrier().unwrap());
    }
}

#[test]
fn a_payload_decode_failure_keeps_the_decoded_record_issuer_veto() {
    let mut raw = proposal();
    edit_fixture(&mut raw, |_, _, record| record["issuer"] = json!("plexus"));
    assert_eq!(
        GrantReview::decode(&raw),
        Err(ReviewError::RecordIssuerMismatch)
    );
    assert_no_answer(&read(&raw));

    raw["grant"]["payload_b64url"] = json!("broken!");
    assert_eq!(GrantReview::decode(&raw), Err(ReviewError::Payload));
    let card = read(&raw);
    assert!(
        card.pending_grant(&card.id, NOW).is_none(),
        "a decoded non-Claustrum issuer must veto decline even when the payload fails"
    );
}

#[test]
fn a_failed_payload_does_not_hide_the_decoded_delivery_deadline_or_grant_id() {
    let original = proposal();
    let grant_id = original["grant"]["card"]["expert"]["grant_id"].clone();
    let expiry = original["expiresAtMs"].as_i64().unwrap();
    for (field, bad) in [
        ("elicitationId", grant_id),
        ("expiresAtMs", json!(expiry + 1)),
    ] {
        let mut raw = original.clone();
        raw[field] = bad;
        assert_eq!(GrantReview::decode(&raw), Err(ReviewError::Outer));
        assert_no_answer(&read(&raw));
        raw["grant"]["payload_b64url"] = json!("broken!");
        assert_eq!(GrantReview::decode(&raw), Err(ReviewError::Payload));
        assert_no_answer(&read(&raw));
    }

    let mut raw = original;
    edit_fixture(&mut raw, |_, _, record| {
        record["computers"] = json!("fleet");
        record["deliver_until_ms"] = json!(expiry - 1);
    });
    assert_eq!(GrantReview::decode(&raw), Err(ReviewError::Record));
    assert_no_answer(&read(&raw));
}

#[test]
fn a_checked_non_grant_record_has_no_answer_path() {
    use cortexkit_fleet_records::{Record, Setting, SettingSubject};

    let record = Record::Setting(Setting {
        id: "10".repeat(16),
        fleet_id: "20".repeat(16),
        issuer: "claustrum".into(),
        subject: SettingSubject {
            guard: "claustrum".into(),
            key: "test".into(),
        },
        value_digest: "30".repeat(32),
        supersedes: None,
        generation: 1,
        issued_at_ms: NOW as u64,
    });
    let encoded = record.canonical_bytes().unwrap();
    assert_eq!(Record::decode(&encoded).unwrap(), record);
    let mut raw = proposal();
    raw["grant"]["record_b64url"] = json!(URL_SAFE_NO_PAD.encode(encoded));
    assert_eq!(GrantReview::decode(&raw), Err(ReviewError::Record));
    assert_no_answer(&read(&raw));
}

fn rerender(outer: &mut Value, edit: impl FnOnce(&mut Value, &mut Value)) {
    use cingulate_grant::{GrantPayload, Names, RecordFacts, canonicalize, render};

    edit_fixture(outer, |payload, card, record| {
        edit(payload, record);
        let payload = canonicalize(&serde_json::to_vec(payload).unwrap()).unwrap();
        let computers = serde_json::from_value::<Vec<String>>(record["computers"].clone()).unwrap();
        let digest = crate::wire::upload::sha256(&payload);
        let payload = GrantPayload::decode(
            &payload,
            RecordFacts {
                id: record["id"].as_str().unwrap(),
                computers: &computers,
                payload_digest: &digest,
                issued_at_ms: record["issued_at_ms"].as_i64().unwrap(),
            },
        )
        .unwrap();
        *card = serde_json::to_value(render(&payload, &Names::default())).unwrap();
    });
}

#[test]
fn readable_grants_outside_the_bot_repository_scope_have_no_answer_path() {
    let suite = cases();
    let plexus = read(&suite["cases"][0]["old_watch"]["items"][1]["card"]);
    assert!(plexus.grant_review().is_some());
    assert_no_answer(&plexus);

    let action = json!({
        "id": "example.read", "definition_digest": "42".repeat(32),
        "label": "Read example", "effect": "read"
    });
    let original = proposal();
    let mut raw = original.clone();
    rerender(&mut raw, |payload, _| {
        payload["rows"][0].as_object_mut().unwrap().remove("groups");
        payload["rows"][0]["actions"] = json!([action]);
        payload["kind"] = json!("grant-payload/v1");
    });
    let v1 = read(&raw);
    assert!(v1.grant_review().is_some());
    assert_no_answer(&v1);

    let mut raw = original.clone();
    rerender(&mut raw, |payload, _| {
        payload["rows"][0]["actions"] = json!([action])
    });
    let action_and_group = read(&raw);
    assert!(action_and_group.grant_review().is_some());
    assert_no_answer(&action_and_group);

    for (field, value) in [
        ("holder", json!({"kind": "computer"})),
        (
            "subject",
            json!({"kind": "credential", "id": "credential:example"}),
        ),
        (
            "resource",
            json!({"kind": "account", "key": "example", "label": "Example"}),
        ),
    ] {
        let mut raw = original.clone();
        rerender(&mut raw, |payload, _| payload["rows"][0][field] = value);
        let vetoed = read(&raw);
        assert!(vetoed.grant_review().is_some(), "{field}");
        assert_no_answer(&vetoed);
    }

    let mut raw = original.clone();
    rerender(&mut raw, |payload, _| {
        payload["decision"] = json!("install")
    });
    let install = read(&raw);
    assert!(install.grant_review().is_some());
    assert_no_answer(&install);

    let mut raw = original;
    rerender(&mut raw, |payload, record| {
        payload["issuer"] = json!("plexus");
        record["issuer"] = json!("plexus");
    });
    raw["requesterLabel"] = json!("reserved:plexus");
    let another_requester = read(&raw);
    assert!(another_requester.grant_review().is_some());
    assert_no_answer(&another_requester);
    raw["requesterLabel"] = json!("reserved:claustrum");
    assert_eq!(
        GrantReview::decode(&raw),
        Err(ReviewError::RequesterMismatch)
    );
    assert_no_answer(&read(&raw));
}

#[test]
fn a_mixed_payload_is_vetoed_whatever_names_stand_beside_it() {
    let mut raw = proposal();
    rerender(&mut raw, |payload, _| {
        let mut row = payload["rows"][0].clone();
        row["holder"] = json!({"kind": "computer"});
        payload["rows"].as_array_mut().unwrap().push(row);
    });
    let mixed = read(&raw);
    assert_eq!(
        mixed.grant_review().unwrap().records()[0].row_facts().len(),
        2
    );
    assert_no_answer(&mixed);
    raw["grant"]["card"]["rows"][0]["holder"]["id"] = json!("forged");
    assert_no_answer(&read(&raw));
}

#[test]
fn an_unknown_payload_kind_only_admits_decline() {
    let mut raw = proposal();
    edit_fixture(&mut raw, |payload, _, _| {
        payload["kind"] = json!("grant-payload/v99")
    });
    assert_decline_only(&raw, ReviewError::Payload);
}

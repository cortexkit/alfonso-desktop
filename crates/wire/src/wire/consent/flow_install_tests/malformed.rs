use super::*;
use crate::wire::vault_answer::VaultAnswer;
use crate::wire::vault_approval::{Authority, CONFIRMING};
use sha2::{Digest, Sha256};

fn refuses(record: &Value, why: &str) {
    let card = card_for(record);
    assert!(
        matches!(card.vault, Some(Err(_))),
        "{why}: expected the vault error"
    );
    assert!(
        card.flow_key_review().is_none(),
        "{why}: disclosed an unverified use"
    );
    assert!(!card.can_grant(), "{why}: became grantable");
    assert!(
        AnswerRequest::new(&card, "approve", vec![]).is_err(),
        "{why}"
    );
    assert!(
        VaultAnswer::new(
            &card,
            "approve",
            &[],
            None,
            card.created_at,
            &Authority::Confirm(CONFIRMING.into())
        )
        .is_err(),
        "{why}"
    );
    assert!(crate::wire::connect::card_needs(&card).is_empty(), "{why}");
    let (listed, _, skipped) = page(&bytes(&json!({"records":[record]}))).unwrap();
    assert!(skipped.is_empty());
    assert_eq!(listed.as_slice(), std::slice::from_ref(&card));
    assert!(matches!(changed(record), WatchEvent::Changed { card: seen, .. } if *seen == card));
}

#[test]
fn flow_install_reviews_refuse_malformed_statements_without_falling_back() {
    for (field, invalid) in [
        ("/request_id", json!("another-request")),
        ("/member_id", json!("fed-computer:AB123")),
        ("/mode", json!("home")),
        ("/durations", json!(["version", "once"])),
        ("/flow/version", json!(8)),
        ("/flow/code_hash", json!("f".repeat(64))),
        ("/use/host", json!("*.anthropic.com")),
        ("/use/location", json!("header:Authorization")),
        ("/use/methods", json!([])),
        ("/use/methods", json!(["POST", "GET"])),
        ("/use/methods", json!(["GET", "GET"])),
        ("/use/methods", json!(["get"])),
        ("/use/methods", json!(["ABCDEFGHIJKLMNOPQ"])),
        ("/connect/name", json!(" ")),
        ("/v", json!("ck-secret-flow-connect-statement/v3")),
    ] {
        let mut record = recording(CONNECT);
        edit_statement(&mut entries(&mut record)[0], |s| {
            *s.pointer_mut(field).unwrap() = invalid
        });
        refuses(&record, field);
    }
    for change in ["padding", "noncanonical", "duplicate nested member"] {
        let mut record = recording(CONNECT);
        let encoded = &mut entries(&mut record)[0]["statement_b64url"];
        let canonical = URL_SAFE_NO_PAD.decode(encoded.as_str().unwrap()).unwrap();
        let original = String::from_utf8(canonical).unwrap();
        *encoded = match change {
            "padding" => format!("{}=", encoded.as_str().unwrap()),
            "noncanonical" => URL_SAFE_NO_PAD.encode(format!(" {original}")),
            _ => URL_SAFE_NO_PAD.encode(original.replace(
                "\"methods\":[\"GET\"]",
                "\"methods\":[],\"methods\":[\"GET\"]",
            )),
        }
        .into();
        refuses(&record, change);
    }
}

pub(super) fn edit_payload(entry: &mut Value, edit: impl FnOnce(&mut Value)) {
    let payload = &mut entry["grant"]["payload_b64url"];
    let mut value = decoded(payload);
    edit(&mut value);
    let canonical = canonical(&value);
    *payload = URL_SAFE_NO_PAD.encode(&canonical).into();
    edit_record(entry, |record| {
        record["payload_digest"] = json!(hex::encode(Sha256::digest(&canonical)))
    });
}

#[test]
fn flow_install_reviews_check_the_record_and_what_it_signs() {
    for (field, invalid) in [
        ("/issuer", json!("cingulate")),
        ("/payload_digest", json!("f".repeat(64))),
        ("/issued_at_ms", json!(DEADLINE - 1)),
        ("/deliver_until_ms", json!(DEADLINE + 1)),
        ("/computers", json!([MACHINE, FINGERPRINT])),
        ("/id", json!("1".repeat(32))),
    ] {
        let mut record = recording(DECLARED);
        edit_record(&mut entries(&mut record)[0], |r| {
            *r.pointer_mut(field).unwrap() = invalid
        });
        refuses(&record, field);
    }
    for (field, invalid) in [
        ("/issuer", json!("cingulate")),
        ("/decision", json!("install")),
        ("/rows/0/holder/version", json!(8)),
        ("/rows/0/holder/code_hash", json!("f".repeat(64))),
        ("/rows/0/holder/machine_id", json!(FINGERPRINT)),
        ("/rows/0/subject/id", json!("category:apikey")),
        ("/rows/0/methods", json!(["GET", "GET"])),
    ] {
        let mut record = recording(DECLARED);
        edit_payload(&mut entries(&mut record)[0], |p| {
            *p.pointer_mut(field).unwrap() = invalid
        });
        refuses(&record, field);
    }
}

/// The page shows what the record says. The vault's own reading of it stands
/// beside the record and changes nothing on the page, whatever it says.
#[test]
fn flow_install_reviews_show_the_record_and_not_what_stands_beside_it() {
    let good = card_for(&recording(DECLARED));
    let good = good.flow_key_review().unwrap();
    for (field, other) in [
        ("/0/holder/flow/machine_id", json!(FINGERPRINT)),
        ("/0/holder/flow/computer/name_source", json!("author")),
        ("/0/subject/name", json!("author-label")),
        ("/0/subject/id", json!("credential:another-key")),
        ("/0/methods", json!(["POST"])),
        ("/0/reads", json!(["Read something"])),
        ("/0/row_key", json!("invented")),
    ] {
        let mut record = recording(DECLARED);
        *entries(&mut record)[0]["grant"]["rows"]
            .pointer_mut(field)
            .unwrap() = other;
        let card = card_for(&record);
        assert_eq!(card.flow_key_review(), Some(good), "{field}");
    }
    let mut record = recording(DECLARED);
    edit_payload(&mut entries(&mut record)[0], |payload| {
        payload["rows"][0]["subject"]["destination"]["use"]["host"] = json!("other.test")
    });
    let card = card_for(&record);
    let shown = format!("{:?}", card.flow_key_review().unwrap());
    assert!(shown.contains("other.test") && !shown.contains("api.openai.com"));
}

#[test]
fn flow_install_reviews_refuse_ambiguous_entries_and_home_fleet_mixes() {
    let mut record = recording(MIXED);
    let uses = entries(&mut record);
    uses[0]["statement_b64url"] = uses[1]["statement_b64url"].clone();
    refuses(&record, "both carriers");
    let mut record = recording(MIXED);
    let uses = entries(&mut record);
    uses[1]["unknown"] = uses[1]
        .as_object_mut()
        .unwrap()
        .remove("statement_b64url")
        .unwrap();
    refuses(&record, "unknown entry");
    let mut record = recording(MIXED);
    let uses = entries(&mut record);
    uses[1]["request_id"] = uses[0]["request_id"].clone();
    let id = uses[0]["request_id"].clone();
    edit_statement(&mut uses[1], |s| s["request_id"] = id);
    refuses(&record, "duplicate request id");
    let mut record = recording(DECLARED);
    let uses = entries(&mut record);
    let mut duplicate = uses[0].clone();
    duplicate["request_id"] = json!("another-request");
    uses.push(duplicate);
    refuses(&record, "duplicate grant id");
    let mut record = recording(DECLARED);
    let entry = &mut entries(&mut record)[0];
    entry["request_id"] = decoded(&entry["grant"]["record_b64url"])["id"].clone();
    refuses(&record, "request id is the grant id");
    let mut record = recording(MIXED);
    edit_statement(&mut entries(&mut record)[1], |s| {
        s["v"] = json!("ck-secret-flow-connect-statement/v1");
        s.as_object_mut().unwrap().remove("mode");
    });
    refuses(&record, "home statement with a fleet grant");
    let mut record = recording(CONNECT);
    record["secretUse"] = json!({"items": []});
    refuses(&record, "conflicting vault fields");
}

#[test]
fn flow_install_reviews_require_one_machine_across_grants() {
    let mut record = recording(DECLARED);
    let uses = entries(&mut record);
    let mut second = uses[0].clone();
    let grant_id = "1".repeat(32);
    second["request_id"] = json!("another-request");
    edit_payload(&mut second, |payload| payload["grant_id"] = json!(grant_id));
    edit_record(&mut second, |record| record["id"] = json!(grant_id));
    uses.push(second.clone());
    assert_eq!(card_for(&record).flow_key_review().unwrap().uses.len(), 2);

    edit_payload(&mut second, |payload| {
        payload["computers"] = json!([FINGERPRINT]);
        payload["rows"][0]["holder"]["machine_id"] = json!(FINGERPRINT);
    });
    edit_record(&mut second, |record| {
        record["computers"] = json!([FINGERPRINT])
    });
    let row = &mut second["grant"]["rows"][0];
    row["holder"]["flow"]["machine_id"] = json!(FINGERPRINT);
    row["row_key"] = json!(
        row["row_key"]
            .as_str()
            .unwrap()
            .replace(MACHINE, FINGERPRINT)
    );
    let mut other = record.clone();
    *entries(&mut other) = vec![second.clone()];
    assert_eq!(
        card_for(&other)
            .flow_key_review()
            .unwrap()
            .machine_id
            .as_deref(),
        Some(FINGERPRINT)
    );
    entries(&mut record)[1] = second;
    refuses(
        &record,
        "two independently valid grants name different machines",
    );
}

#[test]
fn flow_install_duplicate_json_members_cannot_select_a_later_valid_value() {
    let raw = serde_json::to_string(&recording(MIXED)).unwrap();
    let ordinary =
        r#"{"kind":"flow_install","elicitationId":"unrelated","state":"pending","options":[]}"#;
    for key in [
        "kind",
        "flowInstall",
        "flow_identity",
        "install_id",
        "request_id",
        "grant",
        "destination",
        "methods",
    ] {
        let member = format!("\"{key}\":");
        let invalid = raw.replacen(&member, &format!("{member}null,{member}"), 1);
        assert_ne!(invalid, raw, "{key}");
        assert_eq!(
            serde_json::from_str::<Value>(&invalid).unwrap(),
            recording(MIXED)
        );
        assert!(
            card_from_bytes(format!(r#"{{"result":{invalid}}}"#).as_bytes()).is_err(),
            "{key}"
        );
        let body = format!(r#"{{"result":{{"records":[{invalid},{ordinary}]}}}}"#);
        let (listed, _, skipped) = page(body.as_bytes()).unwrap();
        assert_eq!(listed.len(), 1, "{key}");
        assert_eq!(listed[0].id, "unrelated");
        assert_eq!(skipped.len(), 1, "{key}");
        let body = format!(r#"{{"type":"changed","card":{invalid}}}"#);
        assert!(
            matches!(
                item(body.as_bytes()).unwrap().advance(&mut None),
                Some(WatchEvent::Retire(_))
            ),
            "{key}"
        );
    }
    assert!(card_from_bytes(format!(r#"{{"result":null,"result":{raw}}}"#).as_bytes()).is_err());
    assert!(
        card_from_bytes(format!(r#"{{"meta":null,"meta":{{}},"result":{raw}}}"#).as_bytes())
            .is_err()
    );
    assert!(
        page(format!(r#"{{"result":{{"records":[],"records":[{raw}]}}}}"#).as_bytes()).is_err()
    );
    let body = format!(r#"{{"type":"changed","card":null,"card":{raw}}}"#);
    assert!(matches!(
        item(body.as_bytes()).unwrap().advance(&mut None),
        Some(WatchEvent::Retire(None))
    ));
}

#[test]
fn flow_install_reviews_are_not_borrowed_from_conflicting_list_rows() {
    let original = recording(MIXED);
    let mut conflicting = original.clone();
    conflicting["title"] = json!("A different filing");
    let mut unrelated = recording(CONNECT);
    unrelated["elicitationId"] = json!("unrelated");
    let (listed, _, skipped) = page(&bytes(
        &json!({"records":[original, conflicting, unrelated]}),
    ))
    .unwrap();
    assert!(skipped.is_empty());
    assert_eq!(listed.len(), 3);
    assert!(
        listed[..2]
            .iter()
            .all(|card| card.flow_key_review().is_none() && !card.can_grant())
    );
    assert!(listed[2].flow_key_review().is_some());

    // A nested flow grant never becomes a top-level permission card.
    let mut mixed = original;
    mixed["grant"] = entries(&mut mixed)[0]["grant"].clone();
    assert!(card_from_bytes(&bytes(&mixed)).is_err());
}

#[test]
fn flow_install_reviews_are_retired_by_conflicts_on_a_later_page() {
    let original = recording(MIXED);
    let id = original["elicitationId"].as_str().unwrap();
    let mut conflicting = original.clone();
    conflicting["title"] = json!("A different filing");
    let mut unrelated = recording(CONNECT);
    unrelated["elicitationId"] = json!("unrelated");

    let mut list = ListEvidence::default();
    let first = bytes(&json!({"records":[original, unrelated, original], "continuation":"next"}));
    let last = bytes(&json!({"records":[conflicting, original]}));
    assert_eq!(
        list.fold_page(&first, ListPageMode::Display, |line| panic!("{line}"))
            .unwrap(),
        Some(json!("next"))
    );
    assert_eq!(list.cards.len(), 3);
    assert!(
        list.cards
            .iter()
            .all(|card| card.flow_key_review().is_some())
    );
    assert_eq!(
        list.fold_page(&last, ListPageMode::Display, |line| panic!("{line}"))
            .unwrap(),
        None
    );
    assert_eq!(list.cards.len(), 5);
    for card in &list.cards {
        assert_eq!(card.flow_key_review().is_none(), card.id == id);
        assert!(!card.can_grant());
    }
}

/// An automation's card whose keys hold on all computers takes a key for a
/// port, in a record or in a statement. One with a port no service writes can
/// only be declined.
#[test]
fn flow_install_keys_take_a_port_and_refuse_one_no_service_writes() {
    let with = |port: Value| {
        let mut declared = recording(DECLARED);
        edit_payload(&mut entries(&mut declared)[0], |payload| {
            payload["rows"][0]["subject"]["destination"]["use"]["port"] = port.clone();
        });
        let mut connect = recording(CONNECT);
        edit_statement(&mut entries(&mut connect)[0], |statement| {
            statement["use"]["port"] = port;
        });
        [declared, connect]
    };
    for record in with(json!(8443)) {
        assert!(card_for(&record).signable().is_some());
    }
    let why = "This approval can't be read here, so it can only be declined.";
    for port in [json!(443), json!(null)] {
        for record in with(port.clone()) {
            refuses(&record, &port.to_string());
            let card = card_for(&record);
            assert!(card.signable().is_none());
            assert_eq!(card.vault, Some(Err(why.into())), "{port}");
        }
    }
    for untouched in [DECLARED, CONNECT] {
        assert!(card_for(&recording(untouched)).signable().is_some());
    }
}

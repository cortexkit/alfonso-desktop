use serde_json::json;
use subc_protocol::ErrorBody;

use super::*;
use crate::wire::RouteTarget;

const HERE: &str = "00000000000000000000000000000001";
const THERE: &str = "00000000000000000000000000000002";

fn body(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn sender(connection: &str, address: &str) -> Value {
    json!({
        "service": "Gmail",
        "available": true,
        "connection_id": connection,
        "credential_id": "same-credential",
        "account_id": "same-account",
        "address": address,
    })
}

fn senders(rows: Vec<Value>) -> Senders {
    reply(Ok(body(&json!({"senders": rows}))))
}

#[test]
fn unscoped_discovery_matches_the_provider_recording() {
    let records: Value = serde_json::from_slice(include_bytes!(
        "../../../../../../fixtures/email-send-v1.2/calls.json"
    ))
    .unwrap();
    let discovery = &records["discovery"];
    let (target, _, request_body) = request();
    assert_eq!(
        target,
        RouteTarget::ManagementSurface {
            module_id: "plexus".into(),
        }
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&request_body).unwrap(),
        discovery["request"]
    );
    let expected = [Sender {
        account: EmailAccount::Gmail {
            connection_id: "gmail-work".into(),
            credential_id: "oauth:google-workspace".into(),
            account_id: "fixture-google-subject".into(),
            address: "fixture@example.test".into(),
        },
        name: None,
    }];
    assert_eq!(
        reply(Ok(body(&discovery["reply"]))).list(),
        Some(&expected[..])
    );

    // Only the recorded paired requests name a connection. The app always
    // asks for the whole list.
    for paired in ["paired_desktop", "paired_phone"] {
        assert_eq!(
            discovery[paired]["request"],
            json!({"method": "connections.email_senders", "params": {"connection_id": "gmail-work"}})
        );
        assert_eq!(
            reply(Ok(body(&discovery[paired]["reply"]))).list(),
            Some(&expected[..])
        );
    }
}

#[test]
fn only_a_bare_list_is_an_answer_and_empty_is_not_failure() {
    for wrong in [
        json!(null),
        json!([]),
        json!({}),
        json!({"senders": null}),
        json!({"senders": {}}),
        json!({"result": {"senders": []}}),
        json!({"error": {"code": "read_failed"}, "senders": []}),
    ] {
        assert!(reply(Ok(body(&wrong))).is_invalid(), "{wrong}");
    }
    assert!(reply(Ok(b"{\"senders\":".to_vec())).is_invalid());
    assert!(reply(Err(CallError::OutcomeUnknown("test lost reply".into()))).is_invalid());
    let empty = senders(vec![]);
    assert_eq!(empty.list(), Some(&[][..]));
    assert!(!empty.is_pending());
    assert!(!empty.is_invalid());
}

#[test]
fn validates_entry_shape_before_skipping_other_services_and_unavailable_rows() {
    let skipped = vec![
        json!({"service": "Apple Mail", "available": true}),
        json!({"service": "gmail", "available": true}),
        json!({"service": "Gmail ", "available": true}),
        json!({"service": "Gmail", "available": false}),
        json!({"service": "Other", "available": false, "account_id": 5}),
    ];
    assert_eq!(senders(skipped.clone()).list(), Some(&[][..]));
    let good = sender("first", "Example.Sender+Tag@Example.Test");
    assert_eq!(
        senders([skipped, vec![good.clone()]].concat()),
        senders(vec![good.clone()])
    );
    for bad in [
        json!(null),
        json!(["Gmail", true]),
        json!({"available": false}),
        json!({"service": 1, "available": false}),
        json!({"service": "Other"}),
        json!({"service": "Other", "available": "false"}),
    ] {
        assert!(
            senders(vec![good.clone(), bad.clone()]).is_invalid(),
            "{bad}"
        );
    }
}

#[test]
fn duplicate_connection_ids_poison_the_whole_offer_before_filtering() {
    let work = sender("gmail-conn-2b8e", "ana@work.example");
    let studio = sender("gmail-conn-2b8e", "ana@studio.example");
    let other = json!({"service": "Other", "available": true, "connection_id": "gmail-conn-2b8e"});
    let off = json!({"service": "Gmail", "available": false, "connection_id": "gmail-conn-2b8e"});
    for rows in [
        vec![work.clone(), studio],
        vec![other.clone(), work.clone()],
        vec![work, off.clone()],
        vec![other, off],
    ] {
        assert!(
            senders(rows).is_invalid(),
            "duplicate connection was accepted"
        );
    }
}

#[test]
fn distinct_connections_can_share_an_address_and_sign_in_without_losing_exact_bytes() {
    let address = "Éxample.Sender+Tag@Example.Test";
    let result = senders(vec![
        sender("gmail-Work", address),
        sender("gmail-work", address),
    ]);
    let list = result.list().unwrap();
    assert_eq!(list.len(), 2);
    for (row, id) in list.iter().zip(["gmail-Work", "gmail-work"]) {
        assert_eq!(row.address(), address);
        assert_eq!(
            row.account,
            EmailAccount::Gmail {
                connection_id: id.into(),
                credential_id: "same-credential".into(),
                account_id: "same-account".into(),
                address: address.into(),
            }
        );
        assert_eq!(row.name, None);
    }
}

#[test]
fn rejects_each_missing_or_malformed_gmail_identifier_even_beside_a_good_row() {
    let good = sender("first", "one@example.test");
    let second = sender("second", "two@example.test");
    for field in ["connection_id", "credential_id", "account_id"] {
        let mut row = second.clone();
        row.as_object_mut().unwrap().remove(field);
        assert!(
            senders(vec![good.clone(), row]).is_invalid(),
            "missing {field}"
        );
        for invalid in [
            json!(1),
            json!(""),
            json!(" first"),
            json!("interior space"),
            json!("nonbreaking\u{a0}space"),
            json!("control\u{7f}"),
            json!(format!("{}x", "é".repeat(128))),
        ] {
            let mut row = second.clone();
            row[field] = invalid;
            assert!(senders(vec![good.clone(), row]).is_invalid(), "bad {field}");
        }
        let mut row = second.clone();
        row[field] = json!("é".repeat(128));
        assert_eq!(senders(vec![good.clone(), row]).list().unwrap().len(), 2);
    }
}

#[test]
fn a_single_bad_mailbox_invalidates_the_offer_and_limits_are_in_bytes() {
    let good = sender("first", "a@b");
    let local = "é".repeat(32);
    let domain = format!("{}.{}.{}", "a".repeat(63), "b".repeat(63), "c".repeat(61));
    let max = format!("{local}@{domain}");
    assert_eq!(max.len(), 254);
    assert_eq!(
        senders(vec![good.clone(), sender("second", &max)])
            .list()
            .unwrap()[1]
            .address(),
        max
    );

    let mut row = sender("second", "two@example.test");
    for invalid in [
        format!("{max}d"),
        format!("{local}x@example.test"),
        "@b".into(),
        "a@".into(),
        " a@example.test".into(),
        "a@example.test ".into(),
        "Name <a@example.test>".into(),
        "\"quoted\"@example.test".into(),
        "a@[127.0.0.1]".into(),
        "a@example.test,b@example.test".into(),
        "a@example.test:80".into(),
        "a..b@example.test".into(),
        "a@example.-test".into(),
        "a@127.0.0.1".into(),
    ] {
        row["address"] = json!(invalid);
        assert!(
            senders(vec![good.clone(), row.clone()]).is_invalid(),
            "bad mailbox"
        );
    }
    row["address"] = json!(123);
    assert!(senders(vec![good.clone(), row.clone()]).is_invalid());
    row.as_object_mut().unwrap().remove("address");
    assert!(senders(vec![good, row]).is_invalid());
}

fn overview(rows: Vec<Value>) -> Value {
    json!({"digest": "snapshot", "connections": rows, "bots": [], "search": []})
}

fn connection(id: &str, credential: &str, name: &str) -> Value {
    json!({
        "connection_id": id,
        "credential": credential,
        "name": name,
        "state": "active",
    })
}

fn enrich(offer: &Senders, value: &Value) -> Senders {
    let tag = OverviewTag::new(HERE.into(), 7, 10);
    OverviewRead::reply(tag.clone(), Ok(body(value)))
        .enrich(&tag, offer)
        .expect("the overview tag is current")
}

#[test]
fn names_come_only_from_a_complete_overview_with_a_unique_exact_id() {
    let basic = senders(vec![
        sender("work", "Same@Example.Test"),
        sender("home", "Same@Example.Test"),
    ]);
    let work = connection("work", "same-credential", " Work mail ");
    let home = connection("home", "same-credential", "Home mail");
    let wrapped = json!({"result": overview(vec![home.clone(), work.clone()])});
    let offered = enrich(&basic, &wrapped);
    let list = offered.list().unwrap();
    assert_eq!(list[0].name.as_deref(), Some("Work mail"));
    assert_eq!(list[1].name.as_deref(), Some("Home mail"));
    assert_eq!(list[0].account, basic.list().unwrap()[0].account);
    assert_eq!(list[1].account, basic.list().unwrap()[1].account);

    let repeated = enrich(&basic, &overview(vec![work.clone(), work.clone(), home]));
    assert_eq!(repeated.list().unwrap()[0].name, None);
    assert_eq!(
        repeated.list().unwrap()[1].name.as_deref(),
        Some("Home mail")
    );
    let mut renamed = work.clone();
    renamed.as_object_mut().unwrap().remove("name");
    renamed["app_key"] = json!("Gmail");
    renamed["account"] = json!("Work mail");
    let incomplete = overview(vec![work, json!({"connection_id": "other", "name": 42})]);
    for no_names in [
        incomplete,
        json!({ "connections": [connection("work", "same-credential", "No digest")] }),
        json!({"error": {"code": "read_failed"}}),
        overview(vec![]),
        overview(vec![connection(" Work ", "different", "Gmail")]),
        overview(vec![connection("Work", "different", "Gmail")]),
        overview(vec![connection("work", "same-credential", " \u{2003} ")]),
        overview(vec![connection("work", "same-credential", "two\nlines")]),
        overview(vec![renamed]),
    ] {
        assert_eq!(enrich(&basic, &no_names), basic);
    }
    let skipped = senders(vec![json!({"service": "Gmail", "available": false})]);
    let looks_like_gmail = overview(vec![connection("work", "same-credential", "Gmail")]);
    assert_eq!(enrich(&skipped, &looks_like_gmail).list(), Some(&[][..]));
    let tag = OverviewTag::new(HERE.into(), 7, 10);
    let failed = OverviewRead::reply(
        tag.clone(),
        Err(CallError::OutcomeUnknown("test lost reply".into())),
    );
    assert_eq!(failed.enrich(&tag, &offered), Some(basic));
}

#[test]
fn a_current_raw_credential_conflict_overrides_names_and_completeness() {
    let offer = senders(vec![
        sender("work", "a@example.test"),
        sender("home", "b@example.test"),
    ]);
    let matching = connection("work", "same-credential", "Work mail");
    let conflicting = connection("work", "same-credential ", "Work mail");
    let mut dropped = conflicting.clone();
    dropped["name"] = json!(7);
    let incomplete = overview(vec![matching.clone(), dropped]);
    let decoded = read_overview_value(incomplete.clone(), false).unwrap();
    assert!(!decoded.connections_complete);
    assert_eq!(
        decoded.connections.len(),
        1,
        "the contradictory row must be dropped by Overview"
    );
    for conflicting_view in [
        overview(vec![conflicting.clone()]),
        overview(vec![matching.clone(), conflicting.clone()]),
        incomplete,
        json!({"connections": [conflicting]}),
    ] {
        assert!(
            enrich(&offer, &conflicting_view).is_invalid(),
            "a current raw conflict must invalidate every sender"
        );
    }
    let mut no_id = matching.clone();
    no_id["connection_id"] = json!(3);
    no_id["credential"] = json!("contradiction");
    let mut no_credential = matching;
    no_credential["credential"] = json!(["not a credential"]);
    assert_eq!(enrich(&offer, &overview(vec![no_id, no_credential])), offer);
}

#[test]
fn only_the_current_computer_generation_and_read_can_affect_an_offer() {
    let offer = senders(vec![sender("work", "same@example.test")]);
    let current = OverviewTag::new(HERE.into(), 7, 10);
    let conflict = overview(vec![connection("work", "old-credential", "Work mail")]);
    let current_conflict = OverviewRead::reply(current.clone(), Ok(body(&conflict)));
    assert!(
        current_conflict
            .enrich(&current, &offer)
            .unwrap()
            .is_invalid()
    );
    for stale in [
        OverviewTag::new(HERE.into(), 7, 9),
        OverviewTag::new(HERE.into(), 6, 10),
        OverviewTag::new(THERE.into(), 7, 10),
    ] {
        let conflict = OverviewRead::reply(stale.clone(), Ok(body(&conflict)));
        assert!(
            conflict.enrich(&current, &offer).is_none(),
            "stale conflict was applied"
        );
        let failure = OverviewRead::reply(
            stale,
            Err(CallError::OutcomeUnknown("test lost reply".into())),
        );
        assert!(
            failure.enrich(&current, &offer).is_none(),
            "stale failure was applied"
        );
    }

    // The address and connection ID can look the same after reconnecting,
    // even though an old overview's credential would now contradict them.
    let mut new_sender = sender("work", "same@example.test");
    new_sender["credential_id"] = json!("new-credential");
    let after_reconnect = senders(vec![new_sender]);
    let new_connection = OverviewTag::new(HERE.into(), 8, 10);
    assert!(
        current_conflict
            .enrich(&new_connection, &after_reconnect)
            .is_none()
    );
    let new_view = overview(vec![connection("work", "new-credential", "New name")]);
    let named = OverviewRead::reply(new_connection.clone(), Ok(body(&new_view)))
        .enrich(&new_connection, &after_reconnect)
        .unwrap();
    assert_eq!(named.list().unwrap()[0].name.as_deref(), Some("New name"));
    assert_eq!(
        named.list().unwrap()[0].account,
        after_reconnect.list().unwrap()[0].account
    );
}

#[test]
fn malformed_reads_never_print_private_values() {
    let id = "zq-private-connection";
    let account = "zq-private-account";
    let from = "zq-private-from@example.test";
    let to = "zq-private-recipient@example.test";
    let mut row = sender(id, from);
    row["account_id"] = json!(account);
    row["recipient"] = json!(to);
    let valid = senders(vec![row.clone()]);
    row["available"] = json!(to);

    let mut bad = connection(id, account, from);
    bad["account"] = json!(to);
    bad["state"] = json!([from, to]);
    let tag = OverviewTag::new(HERE.into(), 7, 10);
    let diagnostics = crate::log::capture(|| {
        let invalid = senders(vec![row]);
        let overview = OverviewRead::reply(tag.clone(), Ok(body(&overview(vec![bad]))));
        let conflict = overview.enrich(&tag, &valid);
        let mut error = ErrorBody::new(id, from);
        error.detail = Some(json!([account, to]));
        let rejected = reply(Err(CallError::Module(error.clone())));
        let failed_overview = OverviewRead::reply(tag.clone(), Err(CallError::Module(error)));
        assert!(invalid.is_invalid());
        assert!(rejected.is_invalid());
        assert!(conflict.as_ref().is_some_and(Senders::is_invalid));
        assert_eq!(failed_overview.enrich(&tag, &valid), Some(valid.clone()));
        let printed = format!(
            "{valid:?} {invalid:?} {conflict:?} {overview:?} {rejected:?} {failed_overview:?}"
        );
        for value in [id, account, from, to] {
            assert!(
                !printed.contains(value),
                "a read diagnostic printed private data"
            );
        }
    });
    assert!(
        diagnostics.is_empty(),
        "the private reply reader emitted log lines"
    );
}

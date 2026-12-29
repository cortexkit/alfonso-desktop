//! A cause can change how a failure is explained, but not which readings
//! stay visible or whether a retry spends the same saved reset.

use alfonso_wire::{
    clock::Zone,
    wire::{quota, saved_reset},
};
use serde_json::Value;
use subc_client_rs::CallError;

fn sample(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/quota-wire-v7")
        .join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn a_failed_account_and_a_stale_account_keep_their_own_readings() {
    let mut list = sample("usage-get");
    let read = |value: &Value| {
        let mut held = quota::Quotas::default();
        held.apply(quota::Event::Read(
            quota::reply(&serde_json::to_vec(value).unwrap()).unwrap(),
        ));
        held.entries
    };
    let rows = read(&list);
    assert_eq!(rows.len(), 6);
    let failed = rows
        .iter()
        .find(|r| r.account.as_deref() == Some("unread@example.com"))
        .unwrap();
    assert_eq!(failed.error_class.as_deref(), Some("credential_rejected"));
    assert!(failed.usage.is_none());
    let stale = rows
        .iter()
        .find(|r| r.account.as_deref() == Some("stale@example.com"))
        .unwrap();
    assert!(stale.usage.is_some() && stale.stale.is_some());
    let mut removed = 0;
    for row in list["result"].as_array_mut().unwrap() {
        removed += usize::from(row.as_object_mut().unwrap().remove("causes").is_some());
    }
    assert_eq!(removed, 2);
    let older = read(&list);
    assert_eq!(older.len(), rows.len());
    for (with, without) in rows.iter().zip(&older) {
        assert_eq!(
            (&with.account, &with.provider, &with.usage, &with.stale),
            (
                &without.account,
                &without.provider,
                &without.usage,
                &without.stale
            )
        );
    }
}

#[test]
fn only_the_reset_with_a_missing_answer_keeps_its_request_id() {
    let target = saved_reset::Target {
        provider: "claude".into(),
        account: "synthetic".into(),
        person: None,
        kind: Some("session".into()),
    };
    let read = |v: &Value| {
        let result = if v.get("result").is_some() {
            Ok(serde_json::to_vec(v).unwrap())
        } else {
            Err(CallError::Module(
                serde_json::from_value(v.clone()).unwrap(),
            ))
        };
        saved_reset::outcome(&target, result, 1_784_030_430_000, Zone::Utc)
    };
    for case in [
        "error-kind_needed",
        "error-reset_not_on_plan",
        "error-reset_refused",
        "error-reset_answer_missing",
        "nothing-to-reset",
    ] {
        let mut reply = sample(case);
        let current = read(&reply);
        let field = if reply.get("result").is_some() {
            "result"
        } else {
            "detail"
        };
        assert!(
            reply[field]
                .as_object_mut()
                .unwrap()
                .remove("causes")
                .is_some()
        );
        let older = read(&reply);
        assert_eq!(
            current.keep_id,
            case == "error-reset_answer_missing",
            "{case}"
        );
        assert_eq!(
            (older.keep_id, older.reread(), older.tone),
            (current.keep_id, current.reread(), current.tone),
            "{case}"
        );
        assert!(!current.text.is_empty());
    }
}

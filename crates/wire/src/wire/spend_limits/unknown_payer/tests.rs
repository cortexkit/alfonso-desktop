//! The published `budget-unknown-payer-v1` replies, and copies of them with
//! one member changed.

use serde_json::{Value, json};

use super::super::samples::{Set, published};
use super::super::{Status, status_reply};
use super::*;

const UNKNOWN_PAYER: Set = (
    "budget-unknown-payer-v1",
    "c0911e0d6df81c7f86437a863b8e693e777d2ad2f0876527b282cb8459f9df0e",
);

/// The reply recorded in the exchange `name`, as the daemon sends it.
fn reply(name: &str) -> Value {
    let mut exchange: Value = serde_json::from_slice(&published(UNKNOWN_PAYER, name)).unwrap();
    assert_eq!(exchange["request"]["method"], "spend.limits.status");
    exchange["reply"].take()
}

fn status(reply: &Value) -> (Status, Vec<String>) {
    status_reply(&serde_json::to_vec(reply).unwrap()).expect("the status reads")
}

/// The two-key reply with `member` in place of its `unknown_payer`.
fn with_member(member: Value) -> (Status, Vec<String>) {
    let mut reply = reply("two-keys.json");
    reply["result"]["unknown_payer"] = member;
    status(&reply)
}

fn key(id: &str, calls: u64) -> UnknownPayer {
    UnknownPayer {
        credential_id: id.into(),
        calls_this_month: calls,
    }
}

fn read_keys(items: Vec<UnknownPayer>, dropped: usize) -> Sent<Listed<UnknownPayer>> {
    Sent::Read(Listed { items, dropped })
}

#[test]
fn the_published_replies_read_as_sent() {
    let nano = || key("apikey:nano-gpt", 12);
    for (name, expected) in [
        ("none.json", Sent::Absent),
        ("one-key.json", read_keys(vec![nano()], 0)),
        (
            "two-keys.json",
            read_keys(vec![nano(), key("apikey:my-provider:work", 3)], 0),
        ),
    ] {
        let (status, unreadable) = status(&reply(name));
        assert_eq!(status.unknown_payer, expected, "{name}");
        assert_eq!(unreadable, Vec::<String>::new(), "{name}");
    }
}

#[test]
fn a_key_the_vault_does_not_list_is_named_by_its_id() {
    assert_eq!(key("apikey:nano-gpt", 1).id_words(), "nano-gpt");
    assert_eq!(
        key("apikey:my-provider:work", 1).id_words(),
        "my-provider work"
    );
}

#[test]
fn a_member_that_is_not_a_list_costs_nothing_else() {
    let (known, _) = status(&reply("two-keys.json"));
    for member in [json!(null), json!({}), json!("apikey:nano-gpt"), json!(2)] {
        let (status, unreadable) = with_member(member);
        assert_eq!(status.unknown_payer, Sent::Unreadable);
        assert_eq!(unreadable, ["cannot read unknown_payer: not a list"]);
        let rest = Status {
            unknown_payer: known.unknown_payer.clone(),
            ..status
        };
        assert_eq!(rest, known);
    }
}

#[test]
fn a_row_this_app_cannot_read_is_left_out_alone() {
    let good = json!({"credential_id": "apikey:nano-gpt", "calls_this_month": 12});
    for bad in [
        json!(null),
        json!("apikey:other"),
        json!({"calls_this_month": 3}),
        json!({"credential_id": 7, "calls_this_month": 3}),
        json!({"credential_id": " ", "calls_this_month": 3}),
        json!({"credential_id": "apikey:", "calls_this_month": 3}),
        json!({"credential_id": "apikey:other"}),
        json!({"credential_id": "apikey:other", "calls_this_month": null}),
        json!({"credential_id": "apikey:other", "calls_this_month": -1}),
        json!({"credential_id": "apikey:other", "calls_this_month": 0}),
        json!({"credential_id": "apikey:other", "calls_this_month": 1.5}),
    ] {
        let (status, unreadable) = with_member(json!([bad, good]));
        assert_eq!(
            status.unknown_payer,
            read_keys(vec![key("apikey:nano-gpt", 12)], 1),
            "{bad}"
        );
        assert_eq!(unreadable.len(), 1, "{bad}");
        assert!(!unreadable[0].contains("other"), "no id reaches the log");
    }
}

#[test]
fn two_rows_for_one_key_say_nothing_of_it() {
    let row = |id: &str, calls: u64| json!({"credential_id": id, "calls_this_month": calls});
    let (status, _) = with_member(json!([
        row("apikey:nano-gpt", 12),
        row("apikey:other", 5),
        row("apikey:nano-gpt", 3),
    ]));
    assert_eq!(
        status.unknown_payer,
        read_keys(vec![key("apikey:other", 5)], 2)
    );
}

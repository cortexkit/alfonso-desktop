use serde_json::Value;
use subc_protocol::RouteTarget;

use super::*;
use crate::wire::Reach;

const TAVILY: &str = "apikey:tavily:search";
const UNKNOWN: &str = "unknown-key";
const WRONG_UNIT: &str = "apikey:openai:wrong-unit";
const CASH: &str = "apikey:openai:cash";
const IDS: &[&str] = &[TAVILY, UNKNOWN, WRONG_UNIT, CASH];
const COMPUTER: &str = "00000000000000000000000000000002";

fn recording() -> Value {
    serde_json::from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/allowance-left-v1/exchanges.json"
    )))
    .unwrap()
}

fn parse(reply: &Value, ids: &[&str]) -> Result<Left, Failure> {
    left_reply(&serde_json::to_vec(reply).unwrap(), ids)
}

fn reject_edit(edit: impl FnOnce(&mut Value)) {
    let mut reply = recording()["reply"].clone();
    edit(&mut reply["result"]);
    assert_eq!(parse(&reply, IDS), Err(Failure::Unreadable));
}

#[test]
fn tagged_exchange_builds_the_local_request_and_reads_all_four_balances() {
    let exchange = recording();
    let (target, identity, body) = left_request(IDS).unwrap();
    assert_eq!(Op::AllowanceLeft.reach(), Reach::ThisComputer);
    assert_eq!(Op::AllowanceLeft.far_module(), None);
    assert_eq!(
        target,
        RouteTarget::ManagementSurface {
            module_id: "astrocyte".into()
        }
    );
    let (_, status_identity, _) = request(Op::SpendLimitsStatus, &json!({}));
    assert_eq!(identity, status_identity);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        exchange["request"]
    );

    assert_eq!(
        parse(&exchange["reply"], IDS).unwrap(),
        Left {
            time_zone: "UTC".into(),
            month: "2026-01".into(),
            keys: BTreeMap::from([
                (
                    TAVILY.into(),
                    Key {
                        balance: Balance::Active {
                            allowance: Allowance::new("3", Unit::Request).unwrap(),
                            used: "1".into(),
                            left: "2".into(),
                        },
                        computers_missing: vec![COMPUTER.into()],
                    }
                ),
                (
                    UNKNOWN.into(),
                    Key {
                        balance: Balance::None,
                        computers_missing: vec![],
                    }
                ),
                (
                    WRONG_UNIT.into(),
                    Key {
                        balance: Balance::UnitNotBilled {
                            allowance: Allowance::new("7", Unit::Result).unwrap(),
                        },
                        computers_missing: vec![COMPUTER.into()],
                    }
                ),
                (
                    CASH.into(),
                    Key {
                        balance: Balance::Active {
                            allowance: Allowance::new("1.25", Unit::Usd).unwrap(),
                            used: "0.650000001".into(),
                            left: "0.599999999".into(),
                        },
                        computers_missing: vec![COMPUTER.into()],
                    }
                ),
            ]),
        }
    );
}

#[test]
fn request_and_reply_accept_one_to_sixty_four_unique_nonblank_ids() {
    let names: Vec<_> = (0..65).map(|i| format!("key-{i}")).collect();
    let ids: Vec<_> = names.iter().rev().map(String::as_str).collect();
    for credentials in [&ids[..1], &ids[..64]] {
        let (_, _, bytes) = left_request(credentials).unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["params"], json!({"credentials": credentials}));

        let keys: Vec<_> = credentials
            .iter()
            .map(|id| json!({"credential": id, "status": "none", "computers_missing": []}))
            .collect();
        let reply =
            json!({"result": {"time_zone": "Europe/Berlin", "month": "2026-12", "keys": keys}});
        let decoded = parse(&reply, credentials).unwrap();
        assert_eq!(decoded.keys.len(), credentials.len());
        assert_eq!(decoded.time_zone, "Europe/Berlin");
        assert_eq!(decoded.month, "2026-12");
    }
    for credentials in [
        &[][..],
        &ids[..],
        &[""][..],
        &[" \t\u{2003}"][..],
        &["key", "key"][..],
    ] {
        assert_eq!(left_request(credentials), Err(Failure::InvalidCredentials));
        assert_eq!(
            parse(&recording()["reply"], credentials),
            Err(Failure::InvalidCredentials)
        );
    }
}

#[test]
fn reversed_reply_rows_match_the_same_credentials() {
    let mut reply = recording()["reply"].clone();
    let expected = parse(&reply, IDS).unwrap();
    reply["result"]["keys"].as_array_mut().unwrap().reverse();
    assert_eq!(parse(&reply, IDS).unwrap(), expected);
}

#[test]
fn reply_refuses_missing_extra_duplicate_and_malformed_credentials() {
    reject_edit(|result| {
        result["keys"].as_array_mut().unwrap().remove(0);
    });
    reject_edit(|result| {
        let extra = json!({"credential": "extra", "status": "none", "computers_missing": []});
        result["keys"].as_array_mut().unwrap().push(extra);
    });
    for id in [
        json!(TAVILY),
        json!("unrequested"),
        json!(""),
        json!(" \t"),
        json!(42),
        Value::Null,
    ] {
        reject_edit(|result| result["keys"][1]["credential"] = id);
    }
    reject_edit(|result| {
        result["keys"][1]
            .as_object_mut()
            .unwrap()
            .remove("credential");
    });
    reject_edit(|result| result["keys"][1] = json!([]));
    reject_edit(|result| result["keys"] = json!({}));
}

#[test]
fn reply_requires_the_envelope_reporting_zone_and_gregorian_month() {
    let reply = &recording()["reply"];
    assert_eq!(parse(&reply["result"], IDS), Err(Failure::Unreadable));
    assert_eq!(left_reply(b"not json", IDS), Err(Failure::Unreadable));
    for zone in [json!(""), json!(" \n"), json!(0), Value::Null] {
        reject_edit(|result| result["time_zone"] = zone);
    }
    for month in [
        "2026-00",
        "2026-13",
        "2026-1",
        "026-01",
        "02026-01",
        "0000-01",
        "2026-01-01",
        "２０２６-01",
    ] {
        reject_edit(|result| result["month"] = json!(month));
    }
    for field in ["time_zone", "month", "keys"] {
        reject_edit(|result| {
            result.as_object_mut().unwrap().remove(field);
        });
    }
}

#[test]
fn each_status_requires_only_its_own_amount_fields() {
    for field in ["allowance", "used", "left", "status"] {
        reject_edit(|result| {
            result["keys"][0].as_object_mut().unwrap().remove(field);
        });
    }
    for field in ["allowance", "used", "left"] {
        reject_edit(|result| result["keys"][1][field] = Value::Null);
    }
    for field in ["used", "left"] {
        reject_edit(|result| result["keys"][2][field] = json!("0"));
    }
    reject_edit(|result| {
        result["keys"][2]
            .as_object_mut()
            .unwrap()
            .remove("allowance");
    });
    reject_edit(|result| result["keys"][0]["status"] = json!("unknown_status"));
    for allowance in [
        Value::Null,
        json!({"unit": "request", "amount": "0"}),
        json!({"unit": "request", "amount": "1.5"}),
        json!({"unit": "usd", "amount": "1.001"}),
        json!({"unit": "unknown", "amount": "1"}),
    ] {
        reject_edit(|result| result["keys"][0]["allowance"] = allowance);
    }
}

#[test]
fn reply_refuses_invalid_or_duplicate_missing_computers() {
    reject_edit(|result| {
        result["keys"][0]
            .as_object_mut()
            .unwrap()
            .remove("computers_missing");
    });
    for computers in [
        Value::Null,
        json!(COMPUTER),
        json!([COMPUTER, COMPUTER]),
        json!(["0000000000000000000000000000000A"]),
        json!(["0000000000000000000000000000000g"]),
        json!(["0000000000000000000000000000000"]),
        json!(["000000000000000000000000000000000"]),
        json!([1]),
    ] {
        reject_edit(|result| result["keys"][0]["computers_missing"] = computers);
    }
}

#[test]
fn usage_and_left_reject_non_decimal_or_overprecise_amounts() {
    for field in ["used", "left"] {
        for invalid in [
            "",
            "+1",
            "-0",
            "1e0",
            "1E0",
            " 1",
            "1 ",
            "１",
            ".1",
            "1.",
            "1.0.0",
            "0.0000000001",
        ] {
            reject_edit(|result| result["keys"][3][field] = json!(invalid));
        }
        reject_edit(|result| result["keys"][3][field] = json!(0));
        reject_edit(|result| result["keys"][0][field] = json!("0.0"));
    }
}

#[test]
fn zero_and_overage_are_kept_exactly_as_reported() {
    let mut reply = recording()["reply"].clone();
    let keys = &mut reply["result"]["keys"];
    keys[0]["used"] = json!("123456789012345678901234567890");
    keys[0]["left"] = json!("0");
    keys[3]["used"] = json!("0.000000000");
    // Keep the reported balance, not the difference computed from usage.
    keys[3]["left"] = json!("0.000000000");
    let decoded = parse(&reply, IDS).unwrap();
    for (id, used_text, left_text) in [
        (TAVILY, "123456789012345678901234567890", "0"),
        (CASH, "0.000000000", "0.000000000"),
    ] {
        let Balance::Active { used, left, .. } = &decoded.keys[id].balance else {
            panic!("the recorded active balance changed status");
        };
        assert_eq!(used, used_text);
        assert_eq!(left, left_text);
    }
}

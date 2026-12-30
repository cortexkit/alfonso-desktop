use super::*;
use crate::wire::consent;
use serde_json::{Value, json};

fn recorded(case: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/consent-requester-astrocyte-media-v1.2")
        .join(format!("{case}-desktop-get-reply.json"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn projected(reply: &Value) -> Quote {
    let card = consent::card(reply).unwrap();
    show(card.spend_scope.as_ref().unwrap(), |scope, id| {
        match (scope, id) {
            ("alfonso", "example-agent") => Some("CMO".into()),
            ("project", "example-project") => Some("Launch".into()),
            ("workspace", "example-workspace") => Some("Studio projects".into()),
            ("sign_in", "shared-account") => Some("Studio".into()),
            _ => None,
        }
    })
    .unwrap()
}

#[test]
fn a_quote_shows_its_reserve_and_a_limit_shows_what_is_left() {
    let default = projected(&recorded("default-ask"));
    assert_eq!(default.headline, "CMO wants to make one 10-second video");
    assert_eq!(default.project.as_deref(), Some("Launch"));
    assert_eq!(default.model, "example-model · example-provider");
    assert_eq!(default.cost, "About $1.12");
    assert_eq!(
        default.reserve.as_deref(),
        Some("$1.68 is reserved. The provider may charge more.")
    );
    assert!(default.crossings.is_none());
    let ask = projected(&recorded("rule-ask"));
    assert!(ask.crossings.is_none());
    let ordinary = projected(&recorded("ordinary-limit-only"));
    assert_eq!(ordinary.cost, "$1.12");
    assert_eq!(ordinary.reserve, None);
    let crossings = ordinary.crossings.unwrap();
    assert_eq!(crossings.heading, "This goes over a spending limit.");
    assert_eq!(crossings.lines, ["All paid usage: $1.00 left of $1 today."]);
    let card = consent::card(&recorded("overall-limit")).unwrap();
    assert!(
        show(card.spend_scope.as_ref().unwrap(), |_, _| panic!(
            "ordinary card"
        ))
        .is_none()
    );
}

#[test]
fn the_request_carries_both_allowances_and_the_crossed_ordinary_limit() {
    let shown = projected(&recorded("allowance-exhausted"));
    let crossings = shown.crossings.unwrap();
    assert_eq!(
        crossings.heading,
        "This goes over several allowances and limits."
    );
    assert_eq!(
        crossings.lines,
        [
            "CMO · Video: $0.32 left of $2.",
            "Launch · All generated media: $1.32 left of $3 this month.",
            "All paid usage: $0.32 left of $2 today.",
        ]
    );
}

#[test]
fn a_workspace_allowance_refers_to_the_placement_at_request_time() {
    let mut reply = recorded("allowance-exhausted");
    let scope = &mut reply["result"]["scope"];
    assert_eq!(scope["workspace_id"], "example-workspace");
    let allowance = &mut scope["media"]["allowances"][1];
    allowance["scope"] = json!("workspace");
    allowance["id"] = json!("example-workspace");
    let shown = projected(&reply);
    assert_eq!(
        shown.crossings.unwrap().lines[1],
        "Studio projects · All generated media: $1.32 left of $3 this month."
    );
    for other in [Some("different-workspace"), None] {
        let mut mismatch = reply.clone();
        let scope = &mut mismatch["result"]["scope"];
        match other {
            Some(id) => scope["workspace_id"] = json!(id),
            None => {
                scope.as_object_mut().unwrap().remove("workspace_id");
            }
        }
        let read = consent::card(&mismatch).unwrap();
        assert!(consent::AnswerRequest::new(&read, "allow_once", Vec::new()).is_err());
        assert!(consent::AnswerRequest::new(&read, "deny", Vec::new()).is_ok());
    }
}

#[test]
fn ordinary_limits_next_to_an_allowance_name_their_own_targets() {
    let mut reply = recorded("allowance-exhausted");
    let media = &mut reply["result"]["scope"]["media"];
    let scoped = |kind: &str, id: &str| {
        let mut limit = media["limits"][0].clone();
        limit["scope"] = json!(kind);
        limit["id"] = json!(id);
        limit
    };
    media["limits"] = json!([
        scoped("alfonso", "example-agent"),
        scoped("project", "example-project"),
        scoped("sign_in", "shared-account"),
        scoped("project", "another-project"),
    ]);
    let shown = projected(&reply);
    let rows = shown.crossings.unwrap().lines;
    assert_eq!(rows.len(), 6);
    assert_eq!(
        rows[2..],
        [
            "CMO: $0.32 left of $2 today.",
            "Launch: $0.32 left of $2 today.",
            "Studio: $0.32 left of $2 today.",
            "Unknown project: $0.32 left of $2 today.",
        ]
    );
}

#[test]
fn each_limit_names_its_own_scope_even_while_the_deciding_rule_asks() {
    let mut reply = recorded("rule-ask");
    let media = &mut reply["result"]["scope"]["media"];
    let exhausted = recorded("allowance-exhausted");
    media["allowances"] = exhausted["result"]["scope"]["media"]["allowances"].clone();
    let mut limit = exhausted["result"]["scope"]["media"]["limits"][0].clone();
    limit["scope"] = json!("sign_in");
    limit["id"] = json!("shared-account");
    let mut monthly = limit.clone();
    monthly["period"] = json!("month");
    let mut unknown = monthly.clone();
    unknown["scope"] = json!("new_scope");
    media["limits"] = json!([limit, monthly, unknown]);
    let shown = projected(&reply);
    let rows = shown.crossings.unwrap().lines;
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[2], "Studio: $0.32 left of $2 today.");
    assert_eq!(rows[3], "Studio: $0.32 left of $2 this month.");
    assert_eq!(rows[4], "Unknown scope: $0.32 left of $2 this month.");
}

#[test]
fn subcent_quotes_do_not_show_zero_or_round_a_reservation_down() {
    assert_eq!(price(0), "$0.00");
    assert_eq!(price(1), "$0.000000001");
    assert_eq!(price(1_123_456_000), "$1.123456");
    assert_eq!(price(u64::MAX), "$18,446,744,073.709551615");
    let mut reply = recorded("default-ask");
    reply["result"]["scope"]["media"]["max_cost_nanos"] = json!(1_120_000_001);
    let card = projected(&reply);
    assert_eq!(card.cost, "About $1.12");
    assert_eq!(
        card.reserve.as_deref(),
        Some("$1.120000001 is reserved. The provider may charge more.")
    );
}

#[test]
fn a_quote_equal_to_the_reservation_is_shown_once() {
    let card = projected(&recorded("scoped-limit"));
    assert_eq!(card.cost, "$1.12");
    assert_eq!(card.reserve, None);
}

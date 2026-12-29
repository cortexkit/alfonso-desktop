use serde_json::{Value, json};
use subc_protocol::RouteTarget;

use super::*;
use crate::wire::conn::PairedFailure;
use crate::wire::connectors::{Kind, State};
use crate::wire::sync::Candidate;

const PHONE: &[u8] = fixture_bytes!("manage-phone-v1.2-pretag/cases.json");
const DESKTOP: &[u8] = fixture_bytes!("manage-desktop-v1-pretag/cases.json");

const METHODS: [&str; 5] = [
    "manage.logout",
    "manage.remove",
    "manage.reactivate",
    "manage.set_plan",
    "manage.clear_condition",
];

fn pin(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The change that the recorded request asks for.
fn change(request: &Value) -> Change {
    match request["method"].as_str().unwrap() {
        "manage.logout" => Change::SignOut,
        "manage.remove" => Change::Remove,
        "manage.reactivate" => Change::TurnOn,
        "manage.set_plan" => {
            Change::SetPlan(request["params"]["plan_tier"].as_str().map(str::to_owned))
        }
        "manage.clear_condition" => Change::ClearCondition,
        other => panic!("no change for {other}"),
    }
}

/// The login a recorded request is about, as the recorded list has it: the
/// row that a request must be made from.
fn row(id: &str) -> Connector {
    let list = pin(PHONE)["connectors_list"]["reply"]["body"].clone();
    match home_read(Ok(&bytes(&list)), id) {
        HomeRead::Kept(row) => *row,
        other => panic!("{id}: {other:?}"),
    }
}

/// `change` for the listed login `row`.
fn order(row: &Connector, change: Change) -> Order {
    let versions = row.sync.as_ref().map(|sync| {
        let items = sync.items.iter();
        items.map(Candidate::item).collect()
    });
    Order::new(change, &row.id, &row.incarnation, versions)
}

/// Every recorded case of the five changes, by name.
fn cases() -> Vec<(String, Value)> {
    let phone = pin(PHONE);
    let mut cases = Vec::new();
    for method in METHODS {
        for outcome in ["success", "refusals"] {
            for (name, case) in phone["ops"][method][outcome].as_object().unwrap() {
                cases.push((format!("{method} {name}"), case.clone()));
            }
        }
    }
    let desktop = pin(DESKTOP);
    for case in desktop["cases"].as_array().unwrap() {
        if METHODS.contains(&case["request"]["method"].as_str().unwrap()) {
            cases.push((case["name"].as_str().unwrap().into(), case.clone()));
        }
    }
    cases
}

/// Each request that a vault accepted as well formed is the one the app makes
/// from the listed row: the same members, no more and no fewer.
#[test]
fn every_recorded_request_is_made_from_the_row_it_names() {
    let mut made = 0;
    for (name, case) in cases() {
        let params = &case["request"]["params"];
        // These send a body, a version or an id on purpose that no row gives,
        // or name a copy; the last ones name a login the list doesn't have.
        if name.contains("invalid_params")
            || name.contains("reviewed_set.stale")
            || name.contains("not_found.target")
            || name.contains("manage_home_elsewhere")
            || params["id"] == "oauth:anthropic:manage-login"
        {
            continue;
        }
        let id = params["id"]
            .as_str()
            .or(params["credential_id"].as_str())
            .unwrap();
        let mut row = row(id);
        // `row_changed` has the row of before its last change.
        row.incarnation = params["incarnation"].as_str().unwrap().into();
        let (target, _, body) = order(&row, change(&case["request"])).request();
        assert_eq!(
            target,
            RouteTarget::ManagementSurface {
                module_id: "claustrum".into()
            },
            "{name}"
        );
        assert_eq!(pin(&body), case["request"], "{name}");
        made += 1;
    }
    assert_eq!(made, 51);
}

/// The desktop's sign-out names a login that the recorded list leaves out.
#[test]
fn the_desktops_sign_out_names_the_login_and_its_incarnation() {
    let desktop = pin(DESKTOP);
    let case = desktop["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "logout.desktop")
        .unwrap();
    let id = "oauth:anthropic:manage-login";
    let order = Order::new(Change::SignOut, id, "<incarnation>", None);
    assert_eq!(pin(&order.request().2), case["request"]);
}

/// No recording has it: the vault's code takes a plan request without the
/// member for a malformed one, and null for "find it again".
#[test]
fn unrecorded_shape_letting_the_vault_find_the_plan_sends_null() {
    let order = order(&row("apikey:openai:manage-fixture"), Change::SetPlan(None));
    assert_eq!(
        pin(&order.request().2)["params"],
        json!({"credential_id": "apikey:openai:manage-fixture",
            "incarnation": "<incarnation>", "plan_tier": null})
    );
    let done = |reply: Value| answer(&Change::SetPlan(None), Ok(&bytes(&reply)));
    assert_eq!(done(json!({"result": {"plan_tier": null}})), Answer::Done);
    assert_eq!(
        done(json!({"result": {"plan_tier": "pro"}})),
        Answer::Unknown
    );
}

#[test]
fn every_recorded_reply_says_what_became_of_the_change() {
    let mut seen = std::collections::BTreeSet::new();
    for (name, case) in cases() {
        assert_eq!(case["reply"]["frame"], "Response", "{name}");
        let body = &case["reply"]["body"];
        let change = change(&case["request"]);
        let said = answer(&change, Ok(&bytes(body)));
        assert_eq!(
            answer(&change, Ok(&bytes(&body["result"]))),
            said,
            "{name}: a bare reply says the same"
        );
        let error = &body["result"]["error"];
        let message = || error["message"].as_str().map(str::to_owned);
        let expected = match error["code"].as_str() {
            None => Answer::Done,
            Some("approval_declined") => Answer::Refused(Refusal::Check(
                ConfirmationRefusal::Declined {
                    reason: "person",
                    retry_after_ms: None,
                },
                None,
            )),
            Some("approval_unavailable") => Answer::Refused(Refusal::Check(
                ConfirmationRefusal::Unavailable {
                    reason: match error["reason"].as_str() {
                        Some("timeout") => "timeout",
                        // The app has no words of its own for these two: the
                        // vault's sentence stands beside them.
                        Some("no_key" | "not_connected") => "provider_error",
                        other => panic!("{name}: {other:?}"),
                    },
                },
                message(),
            )),
            Some("row_changed" | "not_found") => Answer::Refused(Refusal::Changed),
            Some("sync_not_ready") => Answer::Refused(Refusal::Sync {
                reason: Some("secrets_sync_off".into()),
                message: Some("Sync of saved keys is off on this computer.".into()),
            }),
            Some("phone_not_registered") => Answer::Refused(Refusal::NotPaired),
            Some("manage_home_elsewhere") => Answer::Refused(Refusal::KeptElsewhere),
            Some(
                "invalid_params"
                | "pairing_unavailable"
                | "phone_not_attested"
                | "store_error"
                | "sync_conflict_unresolved",
            ) => Answer::Refused(Refusal::Other),
            Some(other) => panic!("{name}: a new code {other}"),
        };
        assert_eq!(said, expected, "{name}");
        seen.insert(error["code"].as_str().unwrap_or("done").to_owned());
    }
    assert_eq!(seen.len(), 13, "{seen:?}");
}

#[test]
fn unrecorded_shape_unknown_reasons_and_messages_count_like_none() {
    let said = |error: Value| {
        answer(
            &Change::SignOut,
            Ok(&bytes(&json!({"result": {"error": error}}))),
        )
    };
    let unavailable = |message: Option<&str>| {
        Answer::Refused(Refusal::Check(
            ConfirmationRefusal::Unavailable {
                reason: "provider_error",
            },
            message.map(str::to_owned),
        ))
    };
    let code = "approval_unavailable";
    assert_eq!(said(json!({"code": code})), unavailable(None));
    assert_eq!(
        said(json!({"code": code, "reason": "new_one", "message": " "})),
        unavailable(None)
    );
    for unfit in ["two\nlines".to_owned(), "x".repeat(LONGEST_MESSAGE + 1)] {
        let error = json!({"code": code, "reason": "no_key", "message": unfit});
        assert_eq!(said(error), unavailable(None));
    }
    assert_eq!(
        said(json!({"code": "approval_declined", "reason": "backoff", "retry_after_ms": 2001})),
        Answer::Refused(Refusal::Check(
            ConfirmationRefusal::Declined {
                reason: "backoff",
                retry_after_ms: Some(2001),
            },
            None
        ))
    );
    assert_eq!(
        said(json!({"code": "sync_not_ready", "class": "transient"})),
        Answer::Refused(Refusal::Sync {
            reason: None,
            message: None
        })
    );
    assert_eq!(
        said(json!({"code": "statement_outdated"})),
        Answer::Refused(Refusal::Changed)
    );
}

/// Only an answer proves anything: what was lost, or can't be read, is
/// unknown, and what never left or isn't shared changed nothing.
#[test]
fn a_change_without_an_answer_is_unknown_unless_it_never_left() {
    let after = |error: PairedError| answer(&Change::Remove, Err(&error));
    for failure in [
        PairedFailure::TimedOut,
        PairedFailure::AnswerGone,
        PairedFailure::CannotBeReached,
    ] {
        assert_eq!(after(PairedError::Failed(failure)), Answer::Unknown);
    }
    assert_eq!(
        after(PairedError::NotSent(PairedFailure::CannotBeReached)),
        Answer::NotSent
    );
    let refused = |code: &str| PairedError::Refused {
        code: code.into(),
        message: String::new(),
        detail: None,
    };
    assert_eq!(after(PairedError::OperationNotShared), Answer::NotShared);
    assert_eq!(after(refused("fed_not_exposed")), Answer::NotShared);
    assert_eq!(after(refused("busy")), Answer::Refused(Refusal::Other));
    for reply in [
        &b"{"[..],
        br#"{"result":{}}"#,
        br#"{"result":{"removed":false}}"#,
    ] {
        assert_eq!(answer(&Change::Remove, Ok(reply)), Answer::Unknown);
    }
    assert_eq!(
        answer(&Change::SignOut, Ok(br#"{"result":{"removed":true}}"#)),
        Answer::Unknown
    );
}

#[test]
fn the_home_row_is_the_one_its_own_vault_keeps() {
    let list = pin(PHONE)["connectors_list"]["reply"]["body"].clone();
    let read = |list: &Value, id: &str| home_read(Ok(&bytes(list)), id);
    let kept = row("antigravity:google:manage-condition");
    assert_eq!((kept.kind, kept.status.state), (Kind::Account, State::Ok));
    assert!(kept.condition.is_some() && kept.home_computer.is_none());
    // That vault has only a copy of this one, too.
    assert_eq!(read(&list, "oauth:anthropic:manage-copy"), HomeRead::Gone);
    assert_eq!(read(&list, "oauth:anthropic:nowhere"), HomeRead::Gone);
    assert_eq!(
        read(&json!({"result": {"rows": []}}), "any"),
        HomeRead::Gone
    );

    // A vault from before desktops could change logins gives no labels.
    let mut old = list.clone();
    for row in old["result"]["rows"].as_array_mut().unwrap() {
        row.as_object_mut().unwrap().remove("permission_labels");
    }
    for id in ["antigravity:google:manage-condition", "oauth:nowhere"] {
        assert_eq!(read(&old, id), HomeRead::NotServed, "{id}");
    }
}

#[test]
fn a_list_that_was_refused_or_lost_says_whether_to_try_again() {
    let refused = |code: &str, class: &str| {
        let reply = json!({"result": {"error": {"code": code, "class": class}}});
        home_read(Ok(&bytes(&reply)), "any")
    };
    assert_eq!(
        refused("phone_not_registered", "permanent"),
        HomeRead::NotPaired
    );
    assert_eq!(
        refused("pairing_unavailable", "transient"),
        HomeRead::Failed
    );
    assert_eq!(
        refused("phone_access_off", "permanent"),
        HomeRead::NotServed
    );
    assert_eq!(home_read(Ok(b"{}"), "any"), HomeRead::Failed);
    let after = |error: PairedError| home_read(Err(&error), "any");
    assert_eq!(after(PairedError::OperationNotShared), HomeRead::NotServed);
    assert_eq!(
        after(PairedError::Failed(PairedFailure::TimedOut)),
        HomeRead::Failed
    );
}

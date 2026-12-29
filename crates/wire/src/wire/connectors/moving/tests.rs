//! The vault's own recordings, read as the app reads its live answers: every
//! call this app makes is the recorded one, and every answer says what the
//! vault said.

use serde_json::{Value, json};
use subc_protocol::RouteTarget;

use super::*;
use crate::wire::connectors::{Action, Kind, State as RowState, action_request, decode_list};

fn samples() -> Value {
    serde_json::from_str(fixture!("login-move-v1-pretag/vectors.json")).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

const HERE: &str = "oauth:work";
const THERE: &str = "fed-computer:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[test]
fn every_recorded_call_is_the_one_this_app_makes() {
    let samples = samples();
    let cases = samples["operator_op"].as_array().unwrap();
    assert_eq!(cases.len(), 9);
    for case in cases {
        let params = &case["params"];
        let credential_id = params["credential_id"].as_str().unwrap();
        let action = match params["op"].as_str().unwrap() {
            "admin.login_move" => Action::MoveLogin {
                credential_id,
                to: params["to"].as_str().unwrap(),
            },
            "admin.login_move_cancel" => Action::StopLoginMove { credential_id },
            other => panic!("no reader for {other}"),
        };
        let (target, _, body) = action_request(action);
        assert_eq!(
            target,
            RouteTarget::ManagementSurface {
                module_id: "claustrum".into()
            }
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"method": "operator.op", "params": params}),
            "{}",
            case["name"]
        );
    }
}

#[test]
fn every_recorded_answer_is_read_bare_and_wrapped() {
    let stands = |state| Reply::Stands {
        credential_id: HERE.into(),
        state,
        to: THERE.into(),
    };
    let refused = |code: &str, message: &str| {
        Reply::Refused(Refusal {
            code: code.into(),
            message: Some(message.into()),
            check: None,
        })
    };
    let expected = [
        (
            "unknown_computer",
            refused(
                "computer_not_found",
                "None of your computers has that name.",
            ),
        ),
        (
            "older_vault",
            refused(
                "vault_update_needed",
                "Update CortexKit on that computer first.",
            ),
        ),
        (
            "computer_away",
            refused(
                "home_unreachable",
                "That computer isn't on right now, or doesn't share its sign-ins with this one.",
            ),
        ),
        (
            "declined",
            refused("approval_declined", "The operator declined this change."),
        ),
        // Its answer has a code too, the one of the refusal above. Only the
        // state says that the sign-in went on its way.
        ("on_its_way", stands(State::Moving)),
        ("stopped", stands(State::Cancelled)),
        (
            "nothing_to_stop",
            refused(
                "login_move_not_found",
                "This sign-in isn't on its way to another computer.",
            ),
        ),
        ("moved", stands(State::Moved)),
        (
            "moved_already",
            refused(
                "manage_home_elsewhere",
                "Another computer holds this sign-in. Move it from there.",
            ),
        ),
    ];
    let samples = samples();
    let cases = samples["operator_op"].as_array().unwrap();
    assert_eq!(
        cases.iter().map(|case| &case["name"]).collect::<Vec<_>>(),
        expected.iter().map(|(name, _)| name).collect::<Vec<_>>()
    );
    for (case, (name, expected)) in cases.iter().zip(expected) {
        assert_eq!(decode_reply(&bytes(&case["reply"])), expected, "{name}");
        let wrapped = json!({"result": case["reply"]});
        assert_eq!(decode_reply(&bytes(&wrapped)), expected, "{name}, wrapped");
    }
}

/// The vault doesn't record a stop that came too late, or one the other
/// computer never answered; its contract says that the state decides.
#[test]
fn the_state_decides_whatever_was_asked_and_an_unknown_one_is_kept_apart() {
    let mut stopped = samples()["operator_op"][5]["reply"].clone();
    assert_eq!(stopped["state"], "cancelled");
    for (said, state) in [
        ("moved", State::Moved),
        ("moving", State::Moving),
        ("later", State::Unknown),
    ] {
        stopped["state"] = json!(said);
        assert!(matches!(
            decode_reply(&bytes(&stopped)),
            Reply::Stands { state: read, .. } if read == state
        ));
    }
    for unreadable in [
        json!({"state": "moved"}),
        json!({}),
        json!({"error": {"message": "no code"}}),
    ] {
        assert_eq!(decode_reply(&bytes(&unreadable)), Reply::Unreadable);
    }
    assert_eq!(decode_reply(b"not json"), Reply::Unreadable);
}

/// The check on this computer can end without the person having said no. The
/// vault then gives the reason, which the recording of a "no" doesn't have.
#[test]
fn a_check_that_ended_otherwise_keeps_its_reason() {
    let refused = json!({"error": {"class": "transient", "code": "approval_unavailable",
        "reason": "timeout"}});
    let Reply::Refused(refusal) = decode_reply(&bytes(&refused)) else {
        panic!("a refusal")
    };
    assert_eq!(
        refusal.check,
        Some(ConfirmationRefusal::Unavailable { reason: "timeout" })
    );
    assert_eq!(refusal.message, None);
}

#[test]
fn the_recorded_row_says_where_the_sign_in_goes_and_an_unreadable_move_keeps_the_row() {
    let mut row = samples()["connectors_list_row"].clone();
    let read = |row: &Value| {
        let body = json!({"result": {"rows": [row]}});
        decode_list(&bytes(&body)).unwrap().remove(0)
    };
    let on_its_way = read(&row);
    assert_eq!(
        on_its_way.moving,
        Some(Moving {
            to: THERE.into(),
            since_ms: 1_800_000_000_000
        })
    );
    assert_eq!(
        (on_its_way.id.as_str(), on_its_way.kind),
        (HERE, Kind::Account)
    );
    assert_eq!(on_its_way.status.state, RowState::Ok);
    assert_eq!(
        on_its_way.home_computer, None,
        "this computer still keeps it"
    );

    let mut at_rest = on_its_way.clone();
    at_rest.moving = None;
    for moving in [json!(null), json!("soon"), json!({"since_ms": 1})] {
        row["moving"] = moving;
        assert_eq!(read(&row), at_rest);
    }
    row.as_object_mut().unwrap().remove("moving");
    assert_eq!(read(&row), at_rest);
}

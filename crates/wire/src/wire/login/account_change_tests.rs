//! Signing in again with another account than the saved one: the recorded
//! frames and rows of the vault's samples (`login-account-change-v1`), and
//! which starts can carry the person's yes to it.

use serde_json::{Value, json};

use super::*;
use crate::wire::connectors::{RefusalCode, decode_list};
use crate::wire::sync::Item;

fn samples() -> Value {
    serde_json::from_str(fixture!("login-account-change-v1/cases.json")).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn sent(request: Request) -> Value {
    serde_json::from_slice(&request.2).unwrap()
}

#[test]
fn every_recorded_frame_and_row_of_an_account_change_is_read() {
    let old = samples();
    let current: Value =
        serde_json::from_str(fixture!("login-account-change-v1-pretag/cases.json")).unwrap();
    assert_eq!(old.as_object().unwrap().len(), 6);
    assert_eq!(current.as_object().unwrap().len(), 8);
    check_frames(&old, false);
    check_frames(&current, true);
}

fn check_frames(cases: &Value, names_accounts: bool) {
    let person = Some("fixture-person@example.com");
    let work = Some("fixture-work@example.com");
    // Each case: whose account the row is before and after, and whose the
    // done event names; none there means the session ends as another account.
    let mut expected = vec![
        ("other_account", person, person, None),
        ("other_account_allowed", person, work, Some(work)),
        ("same_account", person, person, Some(person)),
        ("new_account_unknown", person, person, Some(person)),
    ];
    if names_accounts {
        expected.extend([
            ("saved_account_unknown", None, None, None),
            ("saved_account_unknown_allowed", None, work, Some(work)),
            ("both_accounts_unknown", None, None, Some(None)),
        ]);
    } else {
        expected.push(("saved_account_unknown", None, work, Some(work)));
    }
    for (name, before, after, done) in expected {
        let case = &cases[name];
        for (rows, whose) in [("connectors_before", before), ("connectors_after", after)] {
            let rows = decode_list(&bytes(&json!({"rows": case[rows]}))).unwrap();
            assert_eq!(rows.len(), 1, "{name}");
            assert_eq!(rows[0].id, "oauth:google", "{name}");
            assert_eq!(rows[0].identity.as_deref(), whose, "{name}");
        }
        let wire = &case["wire"];
        let start = decode_start(&bytes(&wire["start"]["body"])).unwrap();
        assert_eq!(start.mode, Mode::Loopback, "{name}");
        assert!(start.url.is_some(), "{name}");
        assert_eq!(decode_ack(&bytes(&wire["complete"]["body"])), Ok(()));
        let frames = wire["watch"].as_array().unwrap();
        assert_eq!(frames.len(), 3, "{name}");
        assert_eq!(
            decode_event(&bytes(&frames[0]["body"])),
            Ok(Event::Waiting),
            "{name}"
        );
        let ended = decode_event(&bytes(&frames[1]["body"])).unwrap();
        match done {
            None => assert_eq!(
                ended,
                Event::Failed {
                    reason: Failure::AccountChanged,
                    missing_scopes: Vec::new(),
                    message: names_accounts
                        .then(|| frames[1]["body"]["message"].as_str().unwrap().to_owned()),
                },
                "{name}"
            ),
            Some(whose) => {
                let Event::Done { id, identity, .. } = ended else {
                    panic!("{name}: {ended:?}");
                };
                assert_eq!(id, "oauth:google", "{name}");
                assert_eq!(identity.email.as_deref(), whose, "{name}");
            }
        }
        assert_eq!(frames[2]["frame"], "StreamEnd", "{name}");
    }
    let refusals = cases["refusals"].as_object().unwrap();
    assert_eq!(refusals.len(), 3);
    for (name, refused) in refusals {
        assert_eq!(
            decode_start(&bytes(&refused["reply"]["body"])),
            Err(ReplyError::Refused {
                code: RefusalCode::InvalidParams,
                has_message: true
            }),
            "{name}"
        );
    }
}

/// The yes adds `replace_account: true` to a start that replaces a saved
/// sign-in and changes nothing else in it. A start that replaces none has
/// no such request, and no ordinary start says anything about the account.
#[test]
fn only_a_start_that_replaces_a_sign_in_can_carry_the_yes_to_another_account() {
    let items: Vec<Item> = Vec::new();
    let replacing = [
        Start::Replace {
            id: "oauth:google",
            synced: None,
        },
        Start::Replace {
            id: "oauth:google",
            synced: Some(Synced {
                provider: Some("google"),
                items: &items,
            }),
        },
        Start::ReplaceServer {
            id: "oauth:mcp:example",
            resource: "https://mcp.example.com/mcp",
        },
        Start::Rescope {
            resource: None,
            provider: "slack",
            id: "oauth:slack",
            scopes: vec!["search:read"],
        },
    ];
    for start in replacing {
        let ordinary = sent(start_request(start.clone()));
        assert!(
            ordinary["params"].get("replace_account").is_none(),
            "{start:?}"
        );
        let mut allowed = ordinary;
        allowed["params"]["replace_account"] = json!(true);
        assert_eq!(
            replace_account_request(start.clone()).map(sent),
            Some(allowed),
            "{start:?}"
        );
    }
    for start in [
        Start::Connect { provider: "google" },
        Start::Server {
            resource: "https://mcp.example.com/mcp",
            id: "oauth:mcp:example",
        },
        Start::Add {
            provider: "google",
            id: "oauth:google",
            device: false,
            account_id: None,
            media: None,
        },
        Start::ConnectKey {
            provider: "openai",
            id: "apikey:openai",
            connect_ref: "install:one",
            media: None,
        },
    ] {
        assert!(
            sent(start_request(start.clone()))["params"]
                .get("replace_account")
                .is_none(),
            "{start:?}"
        );
        assert!(
            replace_account_request(start.clone()).is_none(),
            "{start:?}"
        );
    }
}

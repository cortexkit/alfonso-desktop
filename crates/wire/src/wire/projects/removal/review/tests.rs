use std::{fs, path::PathBuf};

use serde_json::{Value, json};

use super::*;

mod magic_context;
mod shape;

const AC_COMPUTER: &str = "11111111111111111111111111111111";
const MC_COMPUTER: &str = "0123456789abcdef0123456789abcdef";

fn fixture(dir: &str, name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(dir)
        .join(name);
    fs::read(path).unwrap()
}

/// Agent Coordination's samples record a whole exchange; only its `reply`
/// member is what the service sends back.
fn ac_reply(name: &str) -> Value {
    let recorded: Value =
        serde_json::from_slice(&fixture("prefrontal-project-removal-v1.1", name)).unwrap();
    let reply = recorded["reply"].clone();
    assert!(reply.is_object(), "{name} has no reply object");
    reply
}

fn mc_text(name: &str) -> String {
    String::from_utf8(fixture(
        "mc-project-removal-v2",
        &format!("review-{name}.json"),
    ))
    .unwrap()
}

fn mc_reply(name: &str) -> Value {
    serde_json::from_str(&mc_text(name)).unwrap()
}

fn ac(reply: &Value) -> Result<Review, Error> {
    decode(
        Owner::AgentCoordination,
        &serde_json::to_vec(reply).unwrap(),
        AC_COMPUTER,
    )
}

fn mc(reply: &Value) -> Result<Review, Error> {
    decode(
        Owner::MagicContext,
        &serde_json::to_vec(reply).unwrap(),
        MC_COMPUTER,
    )
}

/// Decode Agent Coordination's full review after changing its `result`.
fn ac_with(change: impl FnOnce(&mut Value)) -> Result<Review, Error> {
    let mut reply = ac_reply("review.json");
    change(&mut reply["result"]);
    ac(&reply)
}

/// Decode one of Magic Context's reviews after changing its `result`.
fn mc_with(name: &str, change: impl FnOnce(&mut Value)) -> Result<Review, Error> {
    let mut reply = mc_reply(name);
    change(&mut reply["result"]);
    mc(&reply)
}

fn groups(result: &mut Value) -> &mut Vec<Value> {
    result["groups"].as_array_mut().unwrap()
}

fn group<'a>(result: &'a mut Value, id: &str) -> &'a mut Value {
    groups(result)
        .iter_mut()
        .find(|g| g["group"] == id)
        .unwrap_or_else(|| panic!("no group {id}"))
}

fn chat(runner: Option<&str>, harness: &str, session_id: &str) -> Chat {
    Chat {
        runner: runner.map(str::to_owned),
        harness: harness.into(),
        session_id: session_id.into(),
    }
}

#[test]
fn agent_coordination_review_keeps_every_recorded_value() {
    let review = ac(&ac_reply("review.json")).unwrap();
    assert_eq!(review.owner(), Owner::AgentCoordination);
    assert_eq!(review.computer(), AC_COMPUTER);
    assert_eq!(review.review_id(), "00000000000000000000000000000001");
    assert_eq!(
        review.review_digest(),
        "853e30bb4366050cae979c12b954a0933bf367b4bcdbb0561711681a8bdb976f"
    );
    assert_eq!(review.created_at_ms(), 1_800_000_000_000);
    assert_eq!(review.expires_at_ms(), 1_802_592_000_000);
    assert_eq!(
        review.facts(),
        &Facts::AgentCoordination(Held {
            quick_sessions: 1,
            worker_chats: 2,
        })
    );
    assert_eq!(
        review.groups(),
        [
            Group {
                id: GroupId::QuickSessions,
                label: "1 quick session chat".into(),
                scope: Scope::Local,
                counts: Counts::Chats { chats: 1 },
                shared_view: None,
                chats: vec![chat(Some("broca"), "broca", "quick-idle")],
            },
            Group {
                id: GroupId::WorkerChats,
                label: "1 worker chat".into(),
                scope: Scope::Local,
                counts: Counts::Chats { chats: 1 },
                shared_view: None,
                chats: vec![chat(Some("broca"), "broca", "alfonso:bg_review_done")],
            },
        ]
    );
}

#[test]
fn agent_coordination_empty_review_is_an_answered_empty_list() {
    let review = ac(&ac_reply("review-empty.json")).unwrap();
    assert_eq!(review.review_id(), "00000000000000000000000000000002");
    assert_eq!(
        review.facts(),
        &Facts::AgentCoordination(Held {
            quick_sessions: 0,
            worker_chats: 0,
        })
    );
    assert!(review.groups().is_empty());
}

#[test]
fn agent_coordination_refusals_are_not_reviews() {
    let recorded: Value = serde_json::from_slice(&fixture(
        "prefrontal-project-removal-v1.1",
        "review-refusals.json",
    ))
    .unwrap();
    let refusals = recorded.as_array().unwrap();
    assert_eq!(refusals.len(), 2);
    for refusal in refusals {
        assert_eq!(ac(&refusal["reply"]), Err(Error::Unreadable));
    }
}

#[test]
fn a_whole_recorded_exchange_is_not_a_reply() {
    let body = fixture("prefrontal-project-removal-v1.1", "review.json");
    assert_eq!(
        decode(Owner::AgentCoordination, &body, AC_COMPUTER),
        Err(Error::Unreadable)
    );
}

#[test]
fn each_service_refuses_the_other_services_review() {
    for name in ["review.json", "review-empty.json"] {
        let reply = ac_reply(name);
        let body = serde_json::to_vec(&reply).unwrap();
        assert_eq!(
            decode(Owner::MagicContext, &body, AC_COMPUTER),
            Err(Error::WrongOwner),
            "{name}"
        );
    }
    for name in ["sharing-on", "sharing-off", "empty"] {
        let body = mc_text(name);
        assert_eq!(
            decode(Owner::AgentCoordination, body.as_bytes(), MC_COMPUTER),
            Err(Error::WrongOwner),
            "{name}"
        );
    }
    // Facts from both services, or from neither, belong to no one service.
    assert_eq!(
        ac_with(|r| r["sharing"] = json!("off")),
        Err(Error::WrongOwner)
    );
    assert_eq!(
        ac_with(|r| {
            r.as_object_mut().unwrap().remove("held");
        }),
        Err(Error::WrongOwner)
    );
    assert_eq!(
        mc_with("empty", |r| {
            r["held"] = json!({"quick_sessions": 0, "worker_chats": 0});
        }),
        Err(Error::WrongOwner)
    );
    assert_eq!(
        mc_with("empty", |r| {
            r.as_object_mut().unwrap().remove("sharing");
        }),
        Err(Error::WrongOwner)
    );
}

#[test]
fn each_service_refuses_the_other_services_groups() {
    assert_eq!(
        ac_with(|r| group(r, "quick_sessions")["group"] = json!("chats")),
        Err(Error::Invalid)
    );
    assert_eq!(
        mc_with("sharing-off", |r| group(r, "chats")["group"] =
            json!("worker_chats")),
        Err(Error::Invalid)
    );
}

#[test]
fn a_review_of_another_computer_is_refused() {
    let body = serde_json::to_vec(&ac_reply("review.json")).unwrap();
    for asked in [
        MC_COMPUTER,
        "",
        " 11111111111111111111111111111111",
        "1111111111111111111111111111111",
    ] {
        assert_eq!(
            decode(Owner::AgentCoordination, &body, asked),
            Err(Error::WrongComputer),
            "{asked:?}"
        );
    }
    let body = mc_text("sharing-on");
    assert_eq!(
        decode(Owner::MagicContext, body.as_bytes(), AC_COMPUTER),
        Err(Error::WrongComputer)
    );
    assert_eq!(
        decode(
            Owner::MagicContext,
            body.as_bytes(),
            &MC_COMPUTER.to_uppercase()
        ),
        Err(Error::WrongComputer)
    );
}

#[test]
fn the_computer_is_an_opaque_name_matched_exactly() {
    let mut reply = mc_reply("sharing-off");
    reply["result"]["computer"] = json!("Ada's laptop");
    let body = serde_json::to_vec(&reply).unwrap();
    let review = decode(Owner::MagicContext, &body, "Ada's laptop").unwrap();
    assert_eq!(review.computer(), "Ada's laptop");

    for blank in ["", "  "] {
        let mut reply = ac_reply("review.json");
        reply["result"]["computer"] = json!(blank);
        let body = serde_json::to_vec(&reply).unwrap();
        assert_eq!(
            decode(Owner::AgentCoordination, &body, blank),
            Err(Error::WrongComputer),
            "{blank:?}"
        );
    }
}

#[test]
fn a_review_must_expire_after_it_was_made() {
    assert_eq!(
        ac_with(|r| r["expires_at_ms"] = r["created_at_ms"].clone()),
        Err(Error::Invalid)
    );
    assert_eq!(
        mc_with("sharing-on", |r| r["expires_at_ms"] =
            json!(1_799_999_999_999u64)),
        Err(Error::Invalid)
    );
    let review = ac_with(|r| {
        r["created_at_ms"] = json!(0);
        r["expires_at_ms"] = json!(1);
    })
    .unwrap();
    assert_eq!((review.created_at_ms(), review.expires_at_ms()), (0, 1));
    for (member, value) in [
        ("created_at_ms", json!(-1)),
        ("created_at_ms", json!(1.5)),
        ("expires_at_ms", json!("1802592000000")),
    ] {
        assert_eq!(
            ac_with(|r| r[member] = value.clone()),
            Err(Error::Unreadable),
            "{member} {value}"
        );
    }
}

#[test]
fn review_id_and_digest_are_lowercase_hex_of_their_length() {
    for id in [
        "0000000000000000000000000000000",
        "000000000000000000000000000000001",
        "0000000000000000000000000000000A",
        "0000000000000000000000000000000g",
        "",
    ] {
        assert_eq!(
            ac_with(|r| r["review_id"] = json!(id)),
            Err(Error::Invalid),
            "{id}"
        );
    }
    let digest = "853e30bb4366050cae979c12b954a0933bf367b4bcdbb0561711681a8bdb976f";
    for bad in [
        digest.to_uppercase(),
        digest[1..].to_owned(),
        format!("{digest}0"),
    ] {
        assert_eq!(
            ac_with(|r| r["review_digest"] = json!(bad)),
            Err(Error::Invalid),
            "{bad}"
        );
    }
}

#[test]
fn agent_coordination_groups_are_local_nonempty_and_counted() {
    assert_eq!(
        ac_with(|r| group(r, "worker_chats")["scope"] = json!("all_computers")),
        Err(Error::Invalid)
    );
    assert_eq!(
        ac_with(|r| group(r, "worker_chats")["counts"]["chats"] = json!(2)),
        Err(Error::Invalid)
    );
    assert_eq!(
        ac_with(|r| {
            let g = group(r, "worker_chats");
            g["counts"]["chats"] = json!(0);
            g["chats"] = json!([]);
        }),
        Err(Error::Invalid)
    );
    assert_eq!(
        ac_with(|r| {
            group(r, "worker_chats")
                .as_object_mut()
                .unwrap()
                .remove("chats");
        }),
        Err(Error::Invalid)
    );
    assert_eq!(
        ac_with(|r| group(r, "worker_chats")["shared_view"] = json!({
            "count": 1,
            "ids_digest": "73c888ba15d393fd8439e78336fbf00af5c7baf565d1a5f85d967bf3b3213139",
            "synced_through": 42
        })),
        Err(Error::Invalid)
    );
    // Held chats are the service's own count, not a total of the groups.
    let review = ac_with(|r| r["held"]["worker_chats"] = json!(9)).unwrap();
    assert_eq!(
        review.facts(),
        &Facts::AgentCoordination(Held {
            quick_sessions: 1,
            worker_chats: 9,
        })
    );
}

#[test]
fn agent_coordination_groups_may_be_sparse_or_reordered() {
    let review = ac_with(|r| {
        groups(r).retain(|g| g["group"] == "worker_chats");
    })
    .unwrap();
    let ids: Vec<_> = review.groups().iter().map(|g| g.id).collect();
    assert_eq!(ids, [GroupId::WorkerChats]);

    let review = ac_with(|r| groups(r).reverse()).unwrap();
    let ids: Vec<_> = review.groups().iter().map(|g| g.id).collect();
    assert_eq!(ids, [GroupId::WorkerChats, GroupId::QuickSessions]);
}

#[test]
fn agent_coordination_chats_name_runner_harness_and_session() {
    for member in ["runner", "harness", "session_id"] {
        assert_eq!(
            ac_with(|r| {
                group(r, "quick_sessions")["chats"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove(member);
            }),
            Err(if member == "runner" {
                Error::Invalid
            } else {
                Error::Unreadable
            }),
            "{member} missing"
        );
        for blank in ["", " "] {
            assert_eq!(
                ac_with(|r| group(r, "quick_sessions")["chats"][0][member] = json!(blank)),
                Err(Error::Invalid),
                "{member} {blank:?}"
            );
        }
    }
}

#[test]
fn agent_coordination_refuses_a_chat_listed_twice() {
    let quick = json!({"harness": "broca", "runner": "broca", "session_id": "quick-idle"});
    assert_eq!(
        ac_with(|r| {
            let g = group(r, "quick_sessions");
            g["chats"].as_array_mut().unwrap().push(quick.clone());
            g["counts"]["chats"] = json!(2);
        }),
        Err(Error::Invalid)
    );
    assert_eq!(
        ac_with(|r| {
            let g = group(r, "worker_chats");
            g["chats"].as_array_mut().unwrap().push(quick.clone());
            g["counts"]["chats"] = json!(2);
        }),
        Err(Error::Invalid)
    );
    // The same session on another runner is another chat.
    let review = ac_with(|r| {
        let g = group(r, "worker_chats");
        g["chats"].as_array_mut().unwrap().push(json!({
            "harness": "broca", "runner": "elsewhere", "session_id": "quick-idle"
        }));
        g["counts"]["chats"] = json!(2);
    })
    .unwrap();
    assert_eq!(review.groups()[1].chats.len(), 2);
}

#[test]
fn debug_output_and_errors_hide_identifiers() {
    let shown = format!(
        "{:?} {:?}",
        ac(&ac_reply("review.json")).unwrap(),
        mc(&mc_reply("sharing-on")).unwrap()
    );
    for secret in [
        AC_COMPUTER,
        MC_COMPUTER,
        "00000000000000000000000000000001",
        "853e30bb4366050cae979c12b954a0933bf367b4bcdbb0561711681a8bdb976f",
        "3d4842e5b0c667c461eef0685bd4f839",
        "ffb22b32f3953988bed4f31a368c8f4a09741f25c63ac2f8100e43a0932a8bd8",
        "73c888ba15d393fd8439e78336fbf00af5c7baf565d1a5f85d967bf3b3213139",
        "quick-idle",
        "alfonso:bg_review_done",
        "legacy",
        "thalamus-harness",
    ] {
        assert!(!shown.contains(secret), "{secret} shown");
    }
    assert!(shown.contains("<redacted>"));
    for error in [
        Error::Unreadable,
        Error::WrongOwner,
        Error::WrongComputer,
        Error::Invalid,
    ] {
        assert!(!error.to_string().is_empty());
    }
}

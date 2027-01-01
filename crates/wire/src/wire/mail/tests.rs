use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::*;
use crate::wire::{Reach, Request, RouteTarget};

fn typed<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

fn agrees(request: Request, want: &Value, module: &str) {
    let (target, _, body) = request;
    assert_eq!(
        target,
        RouteTarget::ManagementSurface {
            module_id: module.into()
        }
    );
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), *want);
}

#[test]
fn mail_registry_served_requests_and_refusals() {
    let dir = registry_dir();
    let mut count = 0;
    for file in std::fs::read_dir(dir).unwrap() {
        let path = file.unwrap().path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let sample: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let req = &sample["request"];
        let body = serde_json::to_vec(&sample["reply"]).unwrap();
        let request = match req["method"].as_str().unwrap() {
            "mail.assignments_read" => {
                replay::<Assignments>(&body, &sample);
                typed::<Scope>(&req["params"]).read()
            }
            "mail.assignments_watch" => {
                replay::<Empty>(&body, &sample);
                typed::<Scope>(&req["params"]).watch()
            }
            "mail.prepare" => {
                if let Some(reply) = replay::<Prepared>(&body, &sample) {
                    assert_eq!(reply.change, typed::<Prepare>(&req["params"]).change);
                }
                typed::<Prepare>(&req["params"]).request()
            }
            "mail.commit" => {
                replay::<Outcome>(&body, &sample);
                typed::<Commit>(&req["params"]).request()
            }
            "mail.result" => {
                replay::<Outcome>(&body, &sample);
                typed::<ResultRequest>(&req["params"]).request()
            }
            "mail.access" | "mail.restrictions" | "mail.restriction_ack" | "mail.active" => {
                continue;
            }
            method => panic!("unexpected method {method} in {}", path.display()),
        };
        count += 1;
        agrees(request, req, "entorhinal");
    }
    assert_eq!(count, 28);
}

fn registry_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/mail-assignments-v1-pretag")
}

fn registry(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(registry_dir().join(format!("{name}.json"))).unwrap())
        .unwrap()
}

#[test]
fn mail_lift_replays_the_change_and_confirmation_on_both_sides() {
    let read = |name| registry(name)["reply"].to_string();
    let prepared = decode::<Prepared>(read("prepare-lift-limit").as_bytes()).unwrap();
    assert_eq!(prepared.change, Change::LiftLimit);
    assert!(prepared.needs_presence);
    assert!(prepared.address.is_none());
    for (name, code) in [
        (
            "prepare-lift-limit-assignments-present",
            RefusalCode::AssignmentsPresent,
        ),
        (
            "prepare-lift-limit-not-restricted",
            RefusalCode::NotRestricted,
        ),
        (
            "commit-lift-limit-stale-after-assign-unassign",
            RefusalCode::Changed,
        ),
    ] {
        let Err(Error::Refused(error)) = decode::<Empty>(read(name).as_bytes()) else {
            panic!("expected a refusal for {name}")
        };
        if code == RefusalCode::AssignmentsPresent {
            assert_eq!(
                error.detail.unwrap().addresses.unwrap(),
                ["billing@example.com"]
            );
        }
        assert_eq!(error.code, code);
    }
    let read_limit = decode::<Assignments>(read("assignments-read-after-lift-waiting").as_bytes())
        .unwrap()
        .limit
        .unwrap();
    for name in ["commit-lift-limit", "result-lift-limit-done"] {
        let Outcome::Done {
            change: Completed::LiftLimit { agent_id, limit },
        } = decode::<Outcome>(read(name).as_bytes()).unwrap()
        else {
            panic!("expected a lift in {name}")
        };
        assert_eq!(agent_id, prepared.agent_id);
        assert!(!limit.restricted);
        assert_eq!(limit.restriction_revision.as_str(), "2");
        assert_eq!(limit.waiting[0].reason, WaitingReason::NotConfirmed);
        assert_eq!(
            limit.waiting[0].computer_id,
            read_limit.waiting[0].computer_id
        );
    }
    assert!(!read_limit.restricted);
    assert_eq!(read_limit.restriction_revision.as_str(), "2");
    let Outcome::Done {
        change:
            Completed::Assignment {
                restriction_revision,
                state,
                ..
            },
    } = decode::<Outcome>(read("commit-assign-after-lift").as_bytes()).unwrap()
    else {
        panic!("expected a new assignment")
    };
    assert_eq!(restriction_revision.as_str(), "3");
    assert_eq!(state, AssignmentState::Pending);

    // Desktop doesn't ask for these provider-only reads. Replay their facts
    // without adding calls to any of the provider routes.
    #[derive(serde::Deserialize)]
    struct Restrictions {
        restrictions: Vec<Restriction>,
    }
    #[derive(serde::Deserialize)]
    struct Restriction {
        agent_id: String,
        broad_access_restricted: bool,
        restriction_revision: Decimal,
    }
    #[derive(serde::Deserialize)]
    struct Access {
        broad_access_restricted: bool,
        restriction_revision: Decimal,
        assignments: Vec<Assignment>,
    }
    for (name, restricted, revision) in [
        ("restrictions-after-lift", false, "2"),
        ("restrictions-re-restricted", true, "3"),
    ] {
        let rows = decode::<Restrictions>(read(name).as_bytes())
            .unwrap()
            .restrictions;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].agent_id, prepared.agent_id);
        assert_eq!(rows[0].broad_access_restricted, restricted);
        assert_eq!(rows[0].restriction_revision.as_str(), revision);
    }
    let access = decode::<Access>(read("access-after-lift").as_bytes()).unwrap();
    assert!(!access.broad_access_restricted);
    assert!(access.assignments.is_empty());
    assert_eq!(access.restriction_revision, read_limit.restriction_revision);
}

#[test]
fn mail_wider_access_uses_the_providers_facts_not_the_address_picker() {
    for (body, expected) in [
        (
            include_bytes!("../../../../../fixtures/apple-mail-access-lift/granted.json")
                .as_slice(),
            Permission::Granted,
        ),
        (
            include_bytes!("../../../../../fixtures/apple-mail-access-lift/none.json").as_slice(),
            Permission::None,
        ),
        (
            include_bytes!("../../../../../fixtures/apple-mail-access-lift/unknown.json")
                .as_slice(),
            Permission::Unknown,
        ),
        (
            br#"{"result":{"abilities":[]}}"#.as_slice(),
            Permission::Unknown,
        ),
        (
            br#"{"outcome":"not_available"}"#.as_slice(),
            Permission::Unknown,
        ),
    ] {
        assert_eq!(apple_mail_permission(body), expected);
    }
    let gmail: Value = serde_json::from_str(fixture!(
        "plexus-0.1.23-pretag/plugin-access-v1/list-mail-limit.json"
    ))
    .unwrap();
    for (case, expected) in [
        ("limited", Permission::Granted),
        ("limited_without_permission", Permission::None),
        ("not_limited", Permission::Unknown),
    ] {
        assert_eq!(
            gmail_permission(gmail[case].to_string().as_bytes()),
            expected,
            "{case}"
        );
    }
    assert_eq!(gmail_permission(b"unreadable"), Permission::Unknown);
}

fn replay<T: DeserializeOwned>(body: &[u8], sample: &Value) -> Option<T> {
    let reply = &sample["reply"];
    let decoded = decode::<T>(body);
    if let Some(code) = reply["error"]["code"].as_str() {
        let Err(Error::Refused(error)) = decoded else {
            panic!("expected a refusal for {}", sample["request"]);
        };
        assert_eq!(error.code, RefusalCode::from(code.to_owned()));
        None
    } else {
        Some(decoded.unwrap_or_else(|e| panic!("{}: {e:?}", sample["request"])))
    }
}

#[test]
fn mail_apple_desktop_provider_examples() {
    let mut count = 0;
    for line in
        include_str!("../../../../../fixtures/apple-mail-source-draft-3/management.jsonl").lines()
    {
        let sample: Value = serde_json::from_str(line).unwrap();
        if sample["caller"] != "desktop" {
            continue;
        }
        count += 1;
        let req = &sample["request"];
        let body = serde_json::to_vec(&sample["response"]).unwrap();
        let sample = json!({"request": req, "reply": sample["response"]});
        let source = Provider::AppleMail;
        let request = match req["method"].as_str().unwrap() {
            "mail.source_addresses" => {
                replay::<Addresses>(&body, &sample);
                addresses_request(source)
            }
            "mail.source_state" => {
                replay::<SourceState>(&body, &sample);
                typed::<SourceStateRequest>(&req["params"]).request(source)
            }
            "mail.source_state_watch" => {
                replay::<Empty>(&body, &sample);
                source_watch(source)
            }
            "mail.gap_seen" => {
                replay::<GapAcknowledged>(&body, &sample);
                typed::<GapSeen>(&req["params"]).request(source)
            }
            method => panic!("unexpected Desktop method {method}"),
        };
        agrees(request, req, "cerebellum");
    }
    assert_eq!(count, 10);
}

/// Apple Mail's own recordings of what it answers this app.
#[test]
fn mail_apple_served_desktop_replies() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/apple-mail-source-v1-pretag");
    let source = Provider::AppleMail;
    let mut count = 0;
    for file in ["addresses", "state", "refusals"] {
        let path = dir.join(file).with_extension("json");
        let samples: Vec<Value> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for sample in samples
            .iter()
            .filter(|sample| sample["caller"] == "desktop")
        {
            let req = &sample["request"];
            let body = serde_json::to_vec(&sample["reply"]).unwrap();
            let request = match req["method"].as_str().unwrap() {
                "mail.source_addresses" => {
                    if let Some(read) = replay::<Addresses>(&body, sample) {
                        assert!(!read.left_out && !read.not_yet, "{}", sample["case"]);
                        let rows = sample["reply"]["result"]["addresses"].as_array().unwrap();
                        assert_eq!(read.addresses.len(), rows.len());
                        let known = |row: &Address| !matches!(row.reason, Some(Reason::Other(_)));
                        assert!(read.addresses.iter().all(known), "{}", sample["case"]);
                    }
                    addresses_request(source)
                }
                "mail.source_state" => {
                    if let Some(read) = replay::<SourceState>(&body, sample) {
                        assert!(!matches!(read.state.code, StateCode::Other(_)));
                    }
                    typed::<SourceStateRequest>(&req["params"]).request(source)
                }
                // The next mail is for Automations; this app never asks.
                "mail.next_batch" => continue,
                method => panic!("unexpected Desktop method {method}"),
            };
            count += 1;
            agrees(request, req, "cerebellum");
        }
    }
    assert_eq!(count, 11);
}

/// A source whose addresses come with a later version says so in its rows, or
/// for itself when it has none to list.
#[test]
fn mail_source_that_gives_no_address_yet_says_so() {
    let read = |result: Value| {
        decode::<Addresses>(json!({"result": result}).to_string().as_bytes()).unwrap()
    };
    let row = |can: bool, reason: Value| {
        json!({"address_id": "a".repeat(64), "address": "billing@example.com",
            "account_name": "Office", "can_assign": can, "reason": reason})
    };
    let reply = read(json!({"source": "gmail", "addresses": [row(false, json!("not_yet"))]}));
    assert!(reply.not_yet && !reply.left_out);
    assert_eq!(reply.addresses[0].reason, Some(Reason::NotYet));
    assert!(read(json!({"source": "gmail", "addresses": [], "not_yet": true})).not_yet);
    assert!(!read(json!({"source": "gmail", "addresses": []})).not_yet);
    assert!(!read(json!({"source": "gmail", "addresses": [row(true, Value::Null)]})).not_yet);
}

#[test]
fn mail_gmail_served_desktop_replies_use_the_management_envelope() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/gmail-source-v1-pretag");
    let mut count = 0;
    for file in std::fs::read_dir(dir).unwrap() {
        let path = file.unwrap().path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        count += 1;
        let recording: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(recording["reply"]["type"], "Response");
        let req = &recording["request"];
        let body = serde_json::to_vec(&recording["reply"]["body"]).unwrap();
        let source = Provider::Gmail;
        let request = match req["method"].as_str().unwrap() {
            "mail.source_addresses" => {
                assert_eq!(decode::<Addresses>(&body).unwrap().source, source);
                addresses_request(source)
            }
            "mail.source_state" => {
                let request = typed::<SourceStateRequest>(&req["params"]);
                let state = decode::<SourceState>(&body).unwrap();
                assert_eq!(state.assignment_id, request.assignment_id);
                assert_eq!(state.revision, request.revision);
                request.request(source)
            }
            "mail.gap_seen" => {
                assert!(decode::<GapAcknowledged>(&body).is_ok());
                typed::<GapSeen>(&req["params"]).request(source)
            }
            method => panic!("unexpected Desktop method {method} in {}", path.display()),
        };
        agrees(request, req, "plexus");
    }
    assert_eq!(count, 11);
}

#[test]
fn mail_envelope_and_counters_are_strict() {
    for body in [
        br#"{}"#.as_slice(),
        br#"{"result":{},"error":{"code":"oops","message":"oops"}}"#,
        br#"{"result":{},"unrelated":1}"#,
        br#"{"error":{"code":"oops"}}"#,
    ] {
        assert!(matches!(decode::<Empty>(body), Err(Error::Unreadable)));
    }
    assert!(decode::<Empty>(br#"{"result":{}}"#).is_ok());
    for revision in ["1", "\"-1\"", "\"01\"", "\"18446744073709551616\""] {
        assert!(serde_json::from_str::<Decimal>(revision).is_err());
    }
    let decimal: Decimal = serde_json::from_str("\"18446744073709551615\"").unwrap();
    assert_eq!(
        serde_json::to_value(decimal).unwrap(),
        "18446744073709551615"
    );
    let newer = json!({"code":"new_kind"});
    assert_eq!(
        typed::<State>(&newer).code,
        StateCode::Other("new_kind".into())
    );
    assert_eq!(
        typed::<Reason>(&json!("new_reason")),
        Reason::Other("new_reason".into())
    );
    assert!(
        matches!(decode::<Empty>(br#"{"error":{"code":"new_error","message":"untrusted"}}"#),
        Err(Error::Refused(Refusal {code: RefusalCode::Other(code), ..})) if code == "new_error")
    );
}

#[test]
fn mail_ops_stay_local_and_fleet_requests_omit_the_agent() {
    use crate::wire::Op;
    for (method, op, req) in [
        (
            "mail.assignments_read",
            Op::MailAssignmentsRead,
            Scope::default().read(),
        ),
        (
            "mail.assignments_watch",
            Op::MailAssignmentsWatch,
            Scope::default().watch(),
        ),
    ] {
        assert_eq!(op.reach(), Reach::ThisComputer);
        agrees(req, &json!({"method":method,"params":{}}), "entorhinal");
    }
    for source in [Provider::AppleMail, Provider::Gmail] {
        for operation in [
            Operation::Addresses,
            Operation::State,
            Operation::Watch,
            Operation::GapSeen,
        ] {
            let op = operation.op(source);
            assert_eq!(op.reach(), Reach::ThisComputer);
            assert_eq!(op.module(), source.module());
        }
    }
}

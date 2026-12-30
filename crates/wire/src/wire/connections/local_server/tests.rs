use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::decode_overview;
use super::*;

const REMOVE: &str = fixture!("connections-app-v1.17/mcp-remove.json");
const REMOVE_LOCAL: &str = fixture!("plexus-0.1.23-pretag/connections-local-mcp-v1/remove.json");
const OVERVIEW: &str = fixture!("plexus-0.1.23-pretag/connections-local-mcp-v1/overview.json");
const ACCEPT: &str = fixture!("plexus-0.1.23-pretag/connections-local-mcp-v1/accept-change.json");

fn body(value: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(value).unwrap())
}

fn refusal(code: &str) -> CallError {
    CallError::Module(serde_json::from_value(json!({ "code": code, "message": "" })).unwrap())
}

#[test]
fn a_removal_is_sent_and_read_as_recorded() {
    let sent = |request: Request| serde_json::from_slice::<Value>(&request.2).unwrap();
    let local: Value = serde_json::from_str(REMOVE_LOCAL).unwrap();
    assert_eq!(sent(remove("plugin-added__acme_files")), local["request"]);
    assert_eq!(remove_reply(body(&local["reply"]["body"])), Answer::Done);
    let recorded: Value = serde_json::from_str(REMOVE).unwrap();
    let added = &recorded["added"];
    assert_eq!(sent(remove("plugin-added__teamdocs")), added["request"]);
    assert_eq!(
        remove_reply(body(&json!({ "result": added["reply"]["body"] }))),
        Answer::Done,
        "wrapped, as the live surface answers"
    );
    let code = recorded["not_added"]["reply"]["body"]["code"].as_str();
    assert_eq!(
        remove_reply(Err(refusal(code.unwrap()))),
        Answer::Refused(Refusal::NotAdded)
    );
}

/// Every request, answer and refusal of the recording.
#[test]
fn an_acceptance_is_sent_and_read_as_recorded() {
    let recorded: Value = serde_json::from_str(ACCEPT).unwrap();
    let play = |case: &Value| {
        let params = &case["request"]["params"];
        let named = |member: &str| params[member].as_str().unwrap().to_owned();
        let request = accept(&named("connection_id"), &named("server_digest"));
        assert_eq!(
            serde_json::from_slice::<Value>(&request.2).unwrap(),
            case["request"]
        );
        let reply = &case["reply"];
        match reply["type"].as_str() {
            Some("Response") => {
                let bare = accept_reply(body(&reply["body"]));
                let wrapped = accept_reply(body(&json!({ "result": reply["body"] })));
                assert_eq!(bare, wrapped);
                bare
            }
            Some("Error") => accept_reply(Err(CallError::Module(
                serde_json::from_value(reply["body"].clone()).unwrap(),
            ))),
            other => panic!("{other:?}"),
        }
    };
    for (case, answer) in [
        ("corrected_after_tools_were_listed", Answer::Done),
        ("corrected_before_the_first_list", Answer::Done),
        ("declined", Answer::Declined),
        ("unchanged", Answer::Unchanged),
    ] {
        assert_eq!(play(&recorded[case]), answer, "{case}");
    }
    for (case, refusal) in recorded["refusals"].as_object().unwrap() {
        let named = match case.as_str() {
            "adapter_protocol_error" => Refusal::AdapterProtocolError,
            "adapter_unavailable" => Refusal::AdapterUnavailable,
            "invalid_digest" => Refusal::Other,
            "local_server_needs_this_computer" => Refusal::NeedsThisComputer,
            "not_added_server" => Refusal::NotAdded,
            "server_changed" | "server_changed_while_asking" => Refusal::ServerChanged,
            "server_not_configured" => Refusal::ServerNotConfigured,
            "unknown_connection" => Refusal::UnknownConnection,
            other => panic!("a refusal without a meaning here: {other}"),
        };
        assert_eq!(play(refusal), Answer::Refused(named), "{case}");
    }
}

/// Codes and outcomes that the recording doesn't have.
#[test]
fn an_older_service_and_an_unknown_answer_are_told_apart() {
    for (code, named) in [
        ("unknown_method", Refusal::TooOld),
        ("something_new", Refusal::Other),
    ] {
        assert_eq!(accept_reply(Err(refusal(code))), Answer::Refused(named));
        assert_eq!(
            accept_reply(body(&json!({ "error": { "code": code, "message": "" } }))),
            Answer::Refused(named)
        );
    }
    let removed = json!({ "outcome": "removed" });
    assert_eq!(accept_reply(body(&removed)), Answer::Lost);
    let unchanged = json!({ "outcome": "unchanged" });
    assert_eq!(remove_reply(body(&unchanged)), Answer::Lost);
}

#[test]
fn only_a_request_that_never_left_is_known_to_have_done_nothing() {
    assert!(matches!(
        remove_reply(Err(crate::wire::no_link())),
        Answer::NotSent(_)
    ));
    let lost = CallError::OutcomeUnknown(Box::new(std::io::Error::other("lost")));
    assert_eq!(remove_reply(Err(lost)), Answer::Lost);
    for odd in [json!({}), json!({ "outcome": 3 }), json!([])] {
        assert_eq!(remove_reply(body(&odd)), Answer::Lost, "{odd}");
    }
    assert_eq!(remove_reply(Ok(b"no json".to_vec())), Answer::Lost);
}

/// The parts a `change` can have or miss, each in a recorded overview. The
/// recording has no word that is newer than this app and nothing unreadable, so
/// those are invented.
#[test]
fn a_change_is_read_part_by_part_and_never_costs_the_row() {
    let read = |change: Value| {
        let mut overview: Value = serde_json::from_str(OVERVIEW).unwrap();
        let rows = overview["connections"].as_array().unwrap().len();
        overview["connections"][0]["change"] = change;
        let overview = decode_overview(&serde_json::to_vec(&overview).unwrap()).unwrap();
        assert!(overview.connections_complete, "of {rows} rows");
        overview.connections[0].change.clone()
    };
    let full = read(json!({
        "reviewed": {
            "command": "python3",
            "args": ["/home/me/notes_server.py"],
            "env_names": ["NOTES_DIR"],
        },
        "differs": ["command", "a_later_word"],
    }))
    .unwrap();
    assert!(full.differs_in("command") && !full.differs_in("env"));
    let reviewed = full.reviewed.unwrap();
    assert_eq!(reviewed.command, "python3");
    assert_eq!(reviewed.args, ["/home/me/notes_server.py"]);
    assert_eq!(reviewed.env_names.unwrap(), ["NOTES_DIR"]);

    let older = read(json!({ "reviewed": { "command": "python3", "args": [] } })).unwrap();
    assert_eq!(older.differs, None);
    assert_eq!(older.reviewed.unwrap().env_names, None);

    assert_eq!(read(json!({})), Some(Change::default()), "it still waits");
    assert_eq!(
        read(json!({ "reviewed": { "command": 3 }, "differs": "command" })),
        Some(Change::default())
    );
    for none in [json!(null), json!("changed"), json!([])] {
        assert_eq!(read(none.clone()), None, "{none}");
    }
}

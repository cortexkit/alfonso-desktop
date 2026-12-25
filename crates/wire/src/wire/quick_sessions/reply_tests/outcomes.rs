use super::*;
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

const OWNER: &str = "example-computer";
const KEY: &str = "open-chat";

fn module_error(reply: &Value) -> CallError {
    let mut error = ErrorBody::new(
        reply["code"].as_str().unwrap(),
        reply["message"].as_str().unwrap(),
    );
    error.detail = reply.get("detail").cloned();
    CallError::Module(error)
}

fn refusal(code: RefusalCode, slot: RefusalSlot, capability: Option<&str>) -> Failure {
    Failure::Refused(Refusal {
        code,
        slot,
        capability: capability.map(str::to_owned),
        package: None,
        version: None,
    })
}

#[test]
fn recorded_open_refusals_map_to_distinct_codes_without_slots() {
    use RefusalCode::*;
    let recording = recording(SESSIONS, "refusals.json");
    let vectors = recording.as_array().unwrap();
    let codes = [
        ProjectNotFound,
        SessionNeedsFolder,
        FolderNotApproved,
        PersonaNotInstalled,
        NotASessionPersona,
        HostUnavailable,
        ModelUnavailable,
        SessionPartsUnsupported,
        RequestKeyReused,
    ];
    assert_eq!(vectors.len(), codes.len());
    for (vector, code) in vectors.iter().zip(codes) {
        let error = module_error(&vector["reply"]);
        assert_eq!(
            open_outcome(Err(&error), OWNER, KEY),
            Err(refusal(code, RefusalSlot::Absent, None))
        );
    }
}

#[test]
fn recorded_persona_refusals_preserve_slot_and_capability() {
    use RefusalCode::*;
    use RefusalSlot::{Absent, Index};
    for (file, code, slot, capability) in [
        ("set-wrong-count.json", InvalidParams, Absent, None),
        ("set-not-a-session.json", NotASessionPersona, Index(1), None),
        (
            "set-not-installed.json",
            PersonaNotInstalled,
            Index(2),
            None,
        ),
        (
            "set-delivery-unsupported.json",
            SessionDeliveryUnsupported,
            Index(0),
            Some("code.read/v1"),
        ),
    ] {
        let error = module_error(&recording(PERSONAS, file)["reply"]);
        assert_eq!(
            set_personas_outcome(Err(&error)),
            Err(refusal(code, slot, capability))
        );
    }
    let open = recording(PERSONAS, "open-delivery-unsupported.json");
    assert_eq!(
        open_outcome(Err(&module_error(&open["reply"])), OWNER, KEY),
        Err(refusal(
            SessionDeliveryUnsupported,
            Absent,
            Some("code.read/v1")
        ))
    );
}

#[test]
fn an_unrecorded_module_code_remains_a_refusal_without_using_message_text() {
    for message in ["persona_not_installed", "different wording"] {
        let error = CallError::Module(ErrorBody::new("new_code", message));
        assert_eq!(
            delete_outcome(Err(&error)),
            Err(refusal(
                RefusalCode::Other("new_code".into()),
                RefusalSlot::Absent,
                None
            ))
        );
    }
}

#[test]
fn an_absent_refusal_slot_is_distinct_from_a_malformed_one() {
    let mut reply = json!({"code": "invalid_params", "message": "ignored", "detail": {}});
    assert_eq!(
        set_personas_outcome(Err(&module_error(&reply))),
        Err(refusal(
            RefusalCode::InvalidParams,
            RefusalSlot::Absent,
            None
        ))
    );
    for invalid in [json!(-1), json!(3), json!(1.0), json!("1"), Value::Null] {
        reply["detail"]["slot"] = invalid;
        assert_eq!(
            set_personas_outcome(Err(&module_error(&reply))),
            Err(refusal(
                RefusalCode::InvalidParams,
                RefusalSlot::Malformed,
                None
            ))
        );
    }
}

#[test]
fn a_non_module_error_known_not_sent_has_its_own_outcome() {
    let error = CallError::DaemonTooOld {
        daemon_ver: "0.38.0".into(),
    };
    assert_eq!(open_outcome(Err(&error), OWNER, KEY), Err(Failure::NotSent));
}

#[test]
fn a_non_module_error_that_may_have_been_sent_is_ambiguous() {
    let error = CallError::OutcomeUnknown("lost reply".into());
    assert_eq!(
        open_outcome(Err(&error), OWNER, KEY),
        Err(Failure::Ambiguous)
    );
}

#[test]
fn an_undecodable_open_success_is_ambiguous() {
    assert_eq!(
        open_outcome(Ok(br#"{"result":{}}"#), OWNER, KEY),
        Err(Failure::Ambiguous)
    );
}

#[test]
fn an_open_row_with_the_wrong_owner_or_attempt_key_is_ambiguous() {
    let body = open_body(chat_row());
    assert_eq!(
        open_outcome(Ok(&body), "other-computer", KEY),
        Err(Failure::Ambiguous)
    );
    assert_eq!(
        open_outcome(Ok(&body), OWNER, "other-key"),
        Err(Failure::Ambiguous)
    );
}

#[test]
fn an_open_row_with_blank_identity_is_ambiguous_and_supplies_no_row() {
    for field in ["id", "session"] {
        for blank in ["", " \t\n"] {
            let mut row = chat_row();
            row[field] = json!(blank);
            assert_eq!(
                open_outcome(Ok(&open_body(row)), OWNER, KEY),
                Err(Failure::Ambiguous)
            );
        }
    }
}

#[test]
fn an_attributed_row_with_another_folder_is_left_for_confirmation() {
    let mut row = chat_row();
    assert_eq!(row["folder"], "/Projects/Example");
    row["folder"] = json!("/Projects/Other");
    let row = open_outcome(Ok(&open_body(row)), OWNER, KEY).unwrap();
    assert_eq!(row.id, "qs_chat");
    assert_eq!(row.folder, "/Projects/Other");
}

#[test]
fn only_a_named_true_delete_is_a_positive_receipt() {
    let deletion = recording(SESSIONS, "delete.json");
    assert_eq!(delete_outcome(Ok(&bytes(&deletion["reply"]))), Ok(()));
    for body in [
        br#"{"result":{"deleted":false}}"#.as_slice(),
        br#"{"result":[true]}"#,
        br#"[{"deleted":true}]"#,
        br#"{"result":{"deleted":"true"}}"#,
        br#"{"deleted":true}"#,
    ] {
        assert_eq!(delete_outcome(Ok(body)), Err(Failure::Ambiguous));
    }
}

#[test]
fn an_undecodable_list_success_is_malformed_not_an_empty_page() {
    for body in [
        br#"[{"sessions":[]}]"#.as_slice(),
        br#"{"sessions":[]}"#,
        br#"{"result":{}}"#,
        br#"{"result":{"sessions":null}}"#,
    ] {
        assert!(matches!(list_outcome(Ok(body)), Err(Failure::Malformed)));
    }
    assert!(
        list_outcome(Ok(br#"{"result":{"sessions":[]}}"#))
            .unwrap()
            .sessions
            .is_empty()
    );
}

#[test]
fn an_undecodable_personas_success_is_malformed() {
    assert_eq!(
        personas_outcome(Ok(br#"{"result":{}}"#)),
        Err(Failure::Malformed)
    );
}

#[test]
fn an_undecodable_set_personas_success_is_malformed() {
    assert_eq!(
        set_personas_outcome(Ok(br#"{"result":{"slots":[]}}"#)),
        Err(Failure::Malformed)
    );
}

/// The folder a person picked is refused by codes of its own, in sentences
/// the app shows as they come.
#[test]
fn recorded_refusals_of_a_picked_folder_have_their_own_codes_and_sentences() {
    let recording = recording(NO_PROJECT, "refusals.json");
    let folders: Vec<&Value> = recording
        .as_array()
        .unwrap()
        .iter()
        .map(|vector| &vector["reply"])
        .filter(|reply| {
            described::FOLDER_REFUSALS
                .iter()
                .any(|(code, _)| reply["code"] == *code)
        })
        .collect();
    let codes = [
        RefusalCode::FolderNotFound,
        RefusalCode::FolderTooBroad,
        RefusalCode::FolderUnavailable,
    ];
    assert_eq!(folders.len(), codes.len());
    for ((reply, code), (_, words)) in folders
        .into_iter()
        .zip(codes)
        .zip(described::FOLDER_REFUSALS)
    {
        assert_eq!(reply["message"], *words);
        let outcome = open_outcome(Err(&module_error(reply)), OWNER, KEY);
        assert_eq!(outcome, Err(refusal(code, RefusalSlot::Absent, None)));
    }
}

use super::*;
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

const OWNER: &str = "example-computer";
const KEY: &str = "open-chat";

#[test]
fn quick_spending_refusal_is_distinct_from_a_check_still_in_progress() {
    let rows = recording("quick-sessions-v1-0.1.3", "refusals.json");
    let mut cases = Vec::new();
    for row in rows.as_array().unwrap() {
        let reply = &row["reply"];
        let code = reply["code"].as_str().unwrap();
        let error = module_error(reply);
        let result = open_outcome(Err(&error), OWNER, KEY).unwrap_err();
        match code {
            "spend_check_unavailable" => {
                assert_eq!(reply["detail"]["causes"][0]["started"], "no");
                assert!(
                    matches!(result,Failure::Refused(r) if r.code == RefusalCode::SpendingNotChecked)
                );
                cases.push("refused");
            }
            "session_open_unconfirmed" => {
                assert_eq!(result, Failure::Ambiguous);
                cases.push(
                    if reply["detail"]["send_awaits"]["reason"] == "spend_check" {
                        "waiting"
                    } else {
                        "unknown"
                    },
                );
            }
            _ => {}
        }
    }
    cases.sort_unstable();
    assert_eq!(cases, ["refused", "unknown", "waiting"]);
}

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
        FolderNotFound,
        FolderTooBroad,
        FolderUnavailable,
        RequestKeyReused,
        Other("persona_capability_unserved".into()),
        Other("persona_capability_unserved".into()),
    ];
    assert_eq!(vectors.len(), codes.len());
    for (vector, code) in vectors.iter().zip(codes) {
        let error = module_error(&vector["reply"]);
        assert_eq!(
            open_outcome(Err(&error), OWNER, KEY),
            Err(refusal(
                code,
                RefusalSlot::Absent,
                vector["reply"]["detail"]["capability"].as_str()
            ))
        );
    }
}

/// What the computer answers when it lost sight of the message itself, and any
/// code this app doesn't know, say nothing of whether the message arrived. An
/// operation it doesn't have, and a store that was busy, wrote nothing.
#[test]
fn an_open_that_ended_in_a_code_that_proves_nothing_is_no_refusal() {
    let outcome = |code: &str| {
        let error = CallError::Module(ErrorBody::new(code, "Try again."));
        open_outcome(Err(&error), OWNER, KEY).unwrap_err()
    };
    for code in [
        "session_store_unavailable",
        "session_open_unconfirmed",
        "change_unconfirmed",
        "new_code",
    ] {
        assert_eq!(outcome(code), Failure::Ambiguous, "{code}");
    }
    for code in ["unknown_method", "store_busy", "persona_unavailable"] {
        assert!(matches!(outcome(code), Failure::Refused(_)), "{code}");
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
    let recording = recording(SESSIONS, "refusals.json");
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

#[test]
fn the_recorded_changes_of_a_model_give_the_row_of_the_session_asked_about() {
    let recorded = recording(SESSIONS, "set-model.json");
    for (name, changed) in [("changed", true), ("same_model", false)] {
        let exchange = &recorded[name];
        let reply = &exchange["reply"];
        let id = exchange["request"]["params"]["id"].as_str().unwrap();
        let (row, says) = decode_set_model(&bytes(reply)).unwrap();
        assert_eq!(says, changed);
        assert_eq!(
            set_model_outcome(Ok(&bytes(reply)), OWNER, id),
            Ok(row.clone())
        );
        assert_eq!(
            serde_json::to_value(&row.model).unwrap(),
            exchange["request"]["params"]["model"]
        );
        assert_eq!(
            described::model_changed(&reply["result"]["session"], changed),
            *reply
        );
        for (owner, id) in [("other-computer", id), (OWNER, "qs_other")] {
            assert_eq!(
                set_model_outcome(Ok(&bytes(reply)), owner, id),
                Err(ModelFailure::Unclear)
            );
        }
        for member in ["session", "changed"] {
            let mut bad = reply.clone();
            bad["result"].as_object_mut().unwrap().remove(member);
            assert_eq!(
                set_model_outcome(Ok(&bytes(&bad)), OWNER, id),
                Err(ModelFailure::Unclear),
                "without {member}"
            );
        }
    }
    let notice = decode_notice(&bytes(&recorded["notice"])).unwrap();
    assert_eq!(notice.changed, Some(vec!["qs_code".to_owned()]));
}

const STUDIO: ModelWords<'_> = ModelWords {
    first: "Studio",
    inside: "Studio",
};
const KEEPS: &str = "Studio didn\u{2019}t change the model. The session keeps the one it has.";

/// What a person reads after the refusal `reply`; none where it tells nothing
/// of whether the model changed.
fn refused_words(reply: &Value) -> Option<String> {
    match set_model_outcome(Err(&module_error(reply)), OWNER, KEY) {
        Err(ModelFailure::Refused { said, .. }) => Some(STUDIO.refused(said.as_deref())),
        Err(ModelFailure::Unclear) => None,
        other => panic!("{reply}: {other:?}"),
    }
}

/// A computer's own sentence is shown as it is, but for a refusal written for
/// whoever builds the request.
#[test]
fn the_recorded_refusals_of_a_model_are_shown_in_their_own_words() {
    let recorded = recording(SESSIONS, "set-model.json");
    let refusals = recorded["refusals"].as_array().unwrap();
    let codes: Vec<&str> = refusals
        .iter()
        .map(|refusal| refusal["reply"]["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        [
            "session_unknown",
            "model_unavailable",
            "host_unavailable",
            "invalid_params"
        ]
    );
    for refusal in refusals {
        let reply = &refusal["reply"];
        let words = if reply["code"] == "invalid_params" {
            KEEPS
        } else {
            reply["message"].as_str().unwrap()
        };
        assert_eq!(refused_words(reply).as_deref(), Some(words));
    }
}

#[test]
fn a_refusal_without_a_sentence_and_every_other_end_have_words_of_the_app() {
    let words =
        |code: &str, message: &str| refused_words(&json!({"code": code, "message": message}));
    assert_eq!(
        words("new_code", "A sentence.").as_deref(),
        Some("A sentence.")
    );
    assert_eq!(words("host_unavailable", " ").as_deref(), Some(KEEPS));
    assert_eq!(
        words("operator_carrier_required", "carrier").as_deref(),
        Some(KEEPS)
    );
    assert_eq!(words("session_store_unavailable", "A sentence."), None);

    let here = ModelWords {
        first: "This computer",
        inside: "this computer",
    };
    assert_eq!(
        here.not_sent(),
        "The request didn\u{2019}t reach this computer. The model wasn\u{2019}t changed."
    );
    assert_eq!(
        here.still_old(),
        "This computer didn\u{2019}t answer clearly, and the session still has its old model. Press Use this model to try again."
    );
    assert_eq!(
        here.unread(),
        "This computer didn\u{2019}t answer, so the model may have changed. The line under the message box shows it once this computer answers again."
    );
}

#[test]
fn a_change_that_never_left_is_told_from_one_without_an_answer() {
    let old = CallError::DaemonTooOld {
        daemon_ver: "0.38.0".into(),
    };
    let lost = CallError::OutcomeUnknown("lost reply".into());
    assert_eq!(
        set_model_outcome(Err(&old), OWNER, KEY),
        Err(ModelFailure::NotSent)
    );
    assert_eq!(
        set_model_outcome(Err(&lost), OWNER, KEY),
        Err(ModelFailure::Unclear)
    );
}

use super::*;

mod outcomes;
mod personas;

const SESSIONS: &str = "quick-sessions-v1.3";
const PERSONAS: &str = "session-personas-v1";
/// The sets that add sessions without a project.
const NO_PROJECT: &str = "quick-sessions-v1-no-project-pretag";
const NO_PROJECT_PERSONAS: &str = "session-personas-v1-no-project-pretag";

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn chat_row() -> Value {
    recording(SESSIONS, "open-chat.json")["reply"]["result"]["session"].clone()
}

fn open_body(row: Value) -> Vec<u8> {
    bytes(&json!({"result": {"session": row}}))
}

fn private_slot() -> Value {
    recording(PERSONAS, "set-private.json")["reply"]["result"]["slots"][0].clone()
}

#[test]
fn success_decoders_require_named_members_in_object_wrappers() {
    let assert_shape = |result: Value, accepts: fn(&[u8]) -> bool| {
        assert!(accepts(&bytes(&json!({"result": result}))));
        assert!(!accepts(&bytes(&json!([result]))));
        assert!(!accepts(&bytes(&result)));
        assert!(!accepts(br#"{"result":[true]}"#));
        assert!(!accepts(br#"{"result":{}}"#));
    };
    assert_shape(json!({"session": chat_row()}), |body| {
        decode_open(body).is_ok()
    });
    assert_shape(json!({"sessions": []}), |body| decode_list(body).is_ok());
    assert_shape(json!({"deleted": true}), |body| decode_delete(body).is_ok());
    assert_shape(
        recording(PERSONAS, "read-default.json")["reply"]["result"].clone(),
        |body| decode_personas(body).is_ok(),
    );
    assert_shape(
        recording(PERSONAS, "set-private.json")["reply"]["result"].clone(),
        |body| decode_set_personas(body).is_ok(),
    );
}

#[test]
fn list_keeps_valid_siblings_in_order_and_reports_typed_row_errors() {
    let first = chat_row();
    let mut blank_id = first.clone();
    blank_id["id"] = json!(" \t\n");
    let mut missing_runner = first.clone();
    missing_runner.as_object_mut().unwrap().remove("runner");
    let mut positional_computer = first.clone();
    positional_computer["computer"] = json!(["example-computer", "Example Computer"]);
    let mut last = recording(SESSIONS, "open-code.json")["reply"]["result"]["session"].clone();
    last["id"] = json!(" qs_code ");
    last["session"] = json!(" quick-session-code ");
    last["title"] = json!("A title");
    let page = decode_list(&bytes(&json!({"result": {"sessions": [
        first, blank_id, missing_runner, positional_computer, last,
    ]}})))
    .unwrap();
    assert_eq!(
        page.sessions,
        [
            decode_open(&open_body(first)).unwrap(),
            decode_open(&open_body(last)).unwrap(),
        ]
    );
    assert_eq!(page.sessions[1].id, " qs_code ");
    assert_eq!(page.sessions[1].session, " quick-session-code ");
    assert_eq!(page.sessions[1].title.as_deref(), Some("A title"));
    assert!(matches!(
        page.dropped.as_slice(),
        [
            DroppedRow {
                index: 1,
                error: RowError::BlankId
            },
            DroppedRow {
                index: 2,
                error: RowError::Shape(_)
            },
            DroppedRow {
                index: 3,
                error: RowError::Shape(_)
            },
        ]
    ));
}

#[test]
fn row_model_options_round_trip_without_changing_the_model_path() {
    let mut row = chat_row();
    for model in [
        json!({"provider": "example", "model": "vendor/family/model"}),
        json!({
            "provider": "example", "model": "vendor/family/model",
            "variant": "high", "service_tier": "fast",
        }),
    ] {
        row["model"] = model.clone();
        let decoded = decode_open(&open_body(row.clone())).unwrap();
        assert_eq!(serde_json::to_value(decoded.model).unwrap(), model);
    }
}

#[test]
fn only_an_omitted_cursor_is_terminal_and_a_fresh_cursor_is_opaque() {
    let page = decode_list(br#"{"result":{"sessions":[]}}"#).unwrap();
    assert!(page.sessions.is_empty() && page.dropped.is_empty());
    assert_eq!(page.next_cursor, Cursor::End);
    for cursor in [Value::Null, json!(" \t"), json!(false), json!(17)] {
        let page = decode_list(&bytes(&json!({
            "result": {"sessions": [chat_row()], "next_cursor": cursor},
        })))
        .unwrap();
        assert_eq!(page.next_cursor, Cursor::Malformed);
        assert_eq!(page.sessions[0].id, "qs_chat");
    }
    let page = decode_list(br#"{"result":{"sessions":[],"next_cursor":" A+/= "}}"#).unwrap();
    assert_eq!(page.next_cursor, Cursor::Next(" A+/= ".into()));
}

#[test]
fn recorded_watch_baselines_and_changes_are_bare_objects() {
    let watch = recording(SESSIONS, "watch.json");
    for (recording, version) in [(&watch["notices"][0], 0), (&watch["reconnect"][0], 3)] {
        assert_eq!(
            decode_notice(&bytes(recording)).unwrap(),
            Notice {
                version,
                changed: Some(vec![]),
                deleted: None,
            }
        );
    }
    assert_eq!(
        decode_notice(&bytes(&watch["notices"][1])).unwrap(),
        Notice {
            version: 1,
            changed: Some(vec!["qs_chat".into()]),
            deleted: None,
        }
    );
    assert_eq!(
        decode_notice(&bytes(&watch["reconnect"][1])).unwrap(),
        Notice {
            version: 4,
            changed: None,
            deleted: Some(vec!["qs_chat".into()]),
        }
    );
}

#[test]
fn malformed_notice_keeps_only_its_valid_version() {
    for body in [
        br#"{"version":2}"#.as_slice(),
        br#"{"version":2,"changed":null,"deleted":["qs_chat"]}"#,
        br#"{"version":2,"changed":[],"deleted":[3]}"#,
    ] {
        assert_eq!(
            decode_notice(body),
            Err(MalformedNotice { version: Some(2) })
        );
    }
    for body in [
        br#"[{"version":2,"changed":[]}]"#.as_slice(),
        br#"{"result":{"version":2,"changed":[]}}"#,
        br#"{"version":"2","changed":[]}"#,
        br#"{"deleted":["qs_chat"]}"#,
    ] {
        assert_eq!(decode_notice(body), Err(MalformedNotice { version: None }));
    }
}

/// One session without a project among others takes none of them with it.
#[test]
fn a_list_keeps_a_row_without_a_project_among_the_others() {
    let first = chat_row();
    let mut own = recording(SESSIONS, "open-code.json")["reply"]["result"]["session"].clone();
    described::without_project(&mut own);
    let last = recording(SESSIONS, "open-folder.json")["reply"]["result"]["session"].clone();
    let page = decode_list(&bytes(&json!({"result": {"sessions": [first, own, last]}}))).unwrap();
    assert!(page.dropped.is_empty());
    let places: Vec<_> = page
        .sessions
        .iter()
        .map(|row| (row.project_id.as_deref(), row.own_folder))
        .collect();
    assert_eq!(
        places,
        [
            (Some("proj_example"), false),
            (None, true),
            (Some("proj_two_roots"), false),
        ]
    );
    assert_eq!(page.sessions[1].folder, described::OWN_FOLDER);
}

#[test]
fn a_row_without_a_project_is_kept_with_a_folder_and_refused_without_one() {
    let mut own = chat_row();
    described::without_project(&mut own);
    assert!(decode_open(&open_body(own.clone())).unwrap().own_folder);
    let mut picked = chat_row();
    described::in_picked_folder(&mut picked);
    let row = decode_open(&open_body(picked.clone())).unwrap();
    assert_eq!((row.project_id, row.own_folder), (None, false));
    assert_eq!(row.folder, described::PICKED_FOLDER);
    picked["folder"] = json!(" ");
    assert!(matches!(
        decode_open(&open_body(picked.clone())),
        Err(RowError::NoPlace)
    ));
    picked.as_object_mut().unwrap().remove("folder");
    assert!(matches!(
        decode_open(&open_body(picked)),
        Err(RowError::Shape(_))
    ));
    // Members of another type are no answer either.
    for (member, value) in [("project_id", Value::Null), ("own_folder", json!("yes"))] {
        let mut row = own.clone();
        row[member] = value;
        assert!(matches!(
            decode_open(&open_body(row)),
            Err(RowError::Shape(_))
        ));
    }
}

#[test]
fn only_true_says_that_a_computer_opens_sessions_without_a_project() {
    let recorded = recording(PERSONAS, "read-default.json")["reply"].clone();
    assert!(!decode_personas(&bytes(&recorded)).unwrap().without_project);
    let mut offers = recorded.clone();
    described::offers_without_project(&mut offers["result"]);
    assert!(decode_personas(&bytes(&offers)).unwrap().without_project);
    for other in [json!(false), Value::Null, json!("true")] {
        offers["result"][WITHOUT_PROJECT] = other;
        assert!(!decode_personas(&bytes(&offers)).unwrap().without_project);
    }
}

/// The recorded rows without a project, and the shapes that tests and
/// pictures make of others, are the same.
#[test]
fn recorded_sessions_without_a_project_say_whose_folder_they_have() {
    for (file, own, make) in [
        (
            "open-without-project.json",
            true,
            described::without_project as fn(&mut Value),
        ),
        (
            "open-picked-folder.json",
            false,
            described::in_picked_folder,
        ),
    ] {
        let reply = recording(NO_PROJECT, file)["reply"].clone();
        let row = decode_open(&bytes(&reply)).unwrap();
        assert_eq!((row.project_id, row.own_folder), (None, own), "{file}");
        let mut made =
            recording(NO_PROJECT, "open-chat.json")["reply"]["result"]["session"].clone();
        make(&mut made);
        let members = |row: &Value| -> Vec<String> {
            let mut members: Vec<String> = row.as_object().unwrap().keys().cloned().collect();
            members.sort();
            members
        };
        let recorded = &reply["result"]["session"];
        assert_eq!(members(&made), members(recorded), "{file}");
        assert_eq!(made.get("own_folder"), recorded.get("own_folder"), "{file}");
    }
}

#[test]
fn every_recorded_row_has_its_title() {
    for file in ["list.json", "list-final-page.json", "list-private.json"] {
        let page = decode_list(&bytes(&recording(NO_PROJECT, file)["reply"])).unwrap();
        assert!(page.dropped.is_empty(), "{file}");
        assert!(!page.sessions.is_empty(), "{file}");
        assert!(
            page.sessions.iter().all(|row| row.title.is_some()),
            "{file}"
        );
    }
}

#[test]
fn recorded_personas_say_that_no_project_is_needed() {
    for file in [
        "read-default.json",
        "read-stored.json",
        "read-not-installed.json",
    ] {
        let reply = recording(NO_PROJECT_PERSONAS, file)["reply"].clone();
        assert!(
            decode_personas(&bytes(&reply)).unwrap().without_project,
            "{file}"
        );
    }
}

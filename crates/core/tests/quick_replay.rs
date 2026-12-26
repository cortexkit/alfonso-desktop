//! Replay the management replies for a chat that has no agent of its own.
//! The tests never open a session or send a message.
use alfonso_core::wire::{
    decode,
    quick_sessions::{Activity, Cursor, Row, decode_delete, decode_list, decode_open},
};
use serde_json::Value;

fn read(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/quick-sessions-v1.4")
        .join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}
fn open(name: &str, persona: &str) -> Row {
    let f = read(name);
    assert_eq!(f["request"]["method"], "session.open");
    let p = &f["request"]["params"];
    let row = decode_open(&serde_json::to_vec(&f["reply"]).unwrap()).unwrap();
    assert_eq!(p["persona"], persona);
    assert_eq!(row.persona, persona);
    assert_eq!(p["host"]["runner"], row.runner);
    assert_eq!(p["host"]["harness"], row.harness);
    assert_eq!(p["model"]["model"], row.model.model);
    assert_eq!(p["model"]["provider"], row.model.provider);
    assert_eq!(row.persona_version, "1.0.0");
    assert_eq!(row.persona_incarnation, "41".repeat(16));
    assert_eq!(p["project_id"], *row.project_id.as_ref().unwrap());
    assert_eq!(p["request_key"], row.open_request_key);
    assert_eq!(p["message"]["text"], "Hello");
    assert!(
        !p["message"]["client_message_id"]
            .as_str()
            .unwrap()
            .is_empty()
    );
    assert!(p["message"].get("parts").is_none());
    assert!(!row.computer.id.is_empty() && !row.computer.name.is_empty());
    assert_eq!(row.title.as_deref(), Some("Hello"));
    assert!(row.created_at_ms > 0 && !row.folder.is_empty());
    assert_ne!(row.id, row.session);
    row
}

#[test]
fn a_project_with_two_folders_opens_in_the_chosen_one() {
    let opened = open("open-folder", "@cortexkit/persona-session-code");
    assert_eq!(opened.project_id.as_deref(), Some("proj_two_roots"));
    assert_eq!(opened.folder, "/Projects/Second");
    assert_eq!(
        read("open-folder")["request"]["params"]["folder"],
        opened.folder
    );
}

#[test]
fn open_receipts_match_a_partial_project_list_and_a_delete_after_reconnect() {
    let chat = open("open-chat", "@cortexkit/persona-session-chat");
    let code = open("open-code", "@cortexkit/persona-session-code");
    let web = open("open-code-web", "@cortexkit/persona-session-code-web");
    let f = read("list");
    assert_eq!(f["request"]["method"], "session.list");
    assert_eq!(
        f["request"]["params"]["project_id"],
        *chat.project_id.as_ref().unwrap()
    );
    let page = decode_list(&serde_json::to_vec(&f["reply"]).unwrap()).unwrap();
    // A list says how each session runs too, which a receipt doesn't.
    let runs = |receipt: Row, activity, at| Row {
        activity: Some(activity),
        last_activity_at_ms: Some(at),
        ..receipt
    };
    assert_eq!(
        page.sessions,
        [
            runs(web, Activity::Working, 1_800_000_090_000),
            runs(code, Activity::Idle, 1_800_000_061_000),
        ]
    );
    assert!(page.dropped.is_empty());
    let Cursor::Next(cursor) = page.next_cursor else {
        panic!("expected a continuation cursor");
    };
    assert!(!cursor.is_empty());
    let last = read("list-final-page");
    assert_eq!(last["request"]["method"], "session.list");
    assert_eq!(last["request"]["params"]["cursor"], cursor);
    assert_eq!(
        last["request"]["params"]["project_id"],
        *chat.project_id.as_ref().unwrap()
    );
    let last = decode_list(&serde_json::to_vec(&last["reply"]).unwrap()).unwrap();
    assert_eq!(last.sessions.as_slice(), std::slice::from_ref(&chat));
    assert!(last.dropped.is_empty());
    assert_eq!(last.next_cursor, Cursor::End);
    let w = read("watch");
    assert_eq!(
        w["request"],
        serde_json::json!({"method":"session.watch","params":{}})
    );
    assert_eq!(
        w["notices"],
        serde_json::json!([{"version":0,"changed":[]},{"version":1,"changed":[chat.id]}])
    );
    assert_eq!(
        w["reconnect"],
        serde_json::json!([{"version":6,"changed":[]},{"version":7,"deleted":[chat.id]}])
    );
    let deletion = read("delete");
    assert_eq!(deletion["request"]["method"], "session.delete");
    assert_eq!(deletion["request"]["params"]["id"], chat.id);
    assert_ne!(
        deletion["request"]["params"]["request_key"],
        chat.open_request_key
    );
    assert!(decode_delete(&serde_json::to_vec(&deletion["reply"]).unwrap()).unwrap());
}

#[test]
fn only_the_project_is_attributed_and_the_scope_is_agentless() {
    let chat = open("open-chat", "@cortexkit/persona-session-chat");
    let stamp = read("scope-stamp");
    assert_eq!(stamp["workdir"], chat.folder);
    assert_eq!(stamp["kind"], "head");
    assert_eq!(stamp["project_id"], *chat.project_id.as_ref().unwrap());
    assert!(stamp.get("agent_id").is_none());
    let fact = &read("attribution")["reply"]["result"]["facts"][0];
    assert_eq!(fact["project_id"], *chat.project_id.as_ref().unwrap());
    assert_eq!(fact["subject"]["session"], chat.session);
    assert_eq!(fact["subject"]["kind"], "session");
    assert_eq!(fact.get("alfonso"), Some(&Value::Null));
}

#[test]
fn open_refusals_are_distinct_from_missing_replies() {
    let fixtures = read("refusals");
    let rows = fixtures.as_array().unwrap();
    let reasons = [
        "project_not_found",
        "session_needs_folder",
        "folder_not_approved",
        "persona_not_installed",
        "not_a_session_persona",
        "host_unavailable",
        "model_unavailable",
        "session_parts_unsupported",
        "folder_not_found",
        "folder_too_broad",
        "folder_unavailable",
        "request_key_reused",
        "persona_capability_unserved",
        "persona_capability_unserved",
    ];
    assert_eq!(rows.len(), reasons.len());
    for (row, code) in rows.iter().zip(reasons) {
        assert_eq!(row["frame"], "error");
        assert_eq!(row["request"]["method"], "session.open");
        assert_eq!(row["reply"]["code"], code);
        assert!(decode::<Value>(&serde_json::to_vec(&row["reply"]).unwrap()).is_err());
        if code == "session_needs_folder" {
            assert!(
                row["reply"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("Choose a project")
            )
        }
    }
}

#[test]
fn stored_order_and_changed_availability_are_distinct() {
    let read = |name: &str| -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/session-personas-v1.3")
            .join(format!("{name}.json"));
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    };
    let saved = read("set-accepted");
    // Saving confirms just the three choices. Only a read lists replacements.
    let stored = read("read-stored");
    let slots = &stored["reply"]["result"]["slots"];
    assert_eq!(
        saved["reply"],
        serde_json::json!({"result":{"slots":slots}})
    );
    let candidates = stored["reply"]["result"]["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 7);
    let private = read("set-private");
    let chosen = &private["request"]["params"]["personas"];
    let confirmed = &private["reply"]["result"]["slots"];
    let digest = "5a2415f826c53a0bd2474d05f515444ade545b7e633701b05832d16ba5fc64fb";
    let selector = format!("local:persona-private-session@{digest}");
    let candidate = &candidates[6];
    assert_eq!(candidate["persona"], selector);
    assert_eq!(candidate["version"], digest);
    assert_eq!(candidate["eligible"], true);
    assert_eq!(chosen[0], selector);
    assert_eq!(confirmed[0]["version"], digest);
    assert_eq!(confirmed.as_array().unwrap().len(), 3);
    for (i, slot) in confirmed.as_array().unwrap().iter().enumerate() {
        assert_eq!(slot["persona"], chosen[i]);
        assert_eq!(slot["state"], "ready");
    }
    let same_title: Vec<_> = candidates
        .iter()
        .filter(|c| c["title"] == "My code helper")
        .collect();
    assert_eq!(same_title.len(), 2);
    assert_eq!(same_title[0]["persona"], slots[0]["persona"]);
    assert_eq!(same_title[0]["eligible"], true);
    assert_eq!(same_title[1]["persona"], "@example/session-search");
    assert_eq!(same_title[1]["eligible"], false);
    assert_eq!(
        same_title[1]["reason"]["code"],
        "session_delivery_unsupported"
    );
    assert_eq!(same_title[1]["reason"]["capability"], "code.read/v1");
    let removed = read("read-not-installed");
    let result = &removed["reply"]["result"];
    assert!(result["slots"][0].get("version").is_none());
    let available = result["candidates"].as_array().unwrap();
    assert_eq!(available.len(), 6);
    assert!(
        available
            .iter()
            .all(|c| c["persona"] != slots[0]["persona"])
    );
    for (name, state) in [
        ("read-default", "ready"),
        ("read-stored", "ready"),
        ("read-not-installed", "not_installed"),
        ("read-unsupported", "unsupported"),
    ] {
        let doc = read(name);
        let result = decode::<Value>(&serde_json::to_vec(&doc["reply"]).unwrap()).unwrap();
        let slots = result["slots"].as_array().unwrap();
        assert_eq!(slots.len(), 3);
        assert_eq!(slots[0]["state"], state);
        if name != "read-default" {
            for (i, s) in slots.iter().enumerate() {
                assert_eq!(s["persona"], saved["request"]["params"]["personas"][i]);
            }
        }
    }
    for (name, code) in [
        ("set-not-a-session", "not_a_session_persona"),
        ("set-not-installed", "persona_not_installed"),
        ("set-wrong-count", "invalid_params"),
        ("set-delivery-unsupported", "session_delivery_unsupported"),
        ("open-delivery-unsupported", "session_delivery_unsupported"),
    ] {
        let doc = read(name);
        assert_eq!(doc["reply"]["code"], code);
        assert!(decode::<Value>(&serde_json::to_vec(&doc["reply"]).unwrap()).is_err());
    }
}

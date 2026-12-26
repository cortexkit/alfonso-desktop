//! A quick session's chat is named by what its row says, exactly.

use serde_json::{Value, json};

use super::*;
use crate::wire::quick_sessions::{decode_list, decode_open};

fn recording(archive: &str, name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(archive)
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The recorded open receipt's row, moved to computer `owner` as row `id`,
/// with nothing else changed.
fn row(owner: &str, id: &str) -> Row {
    let mut reply = recording("quick-sessions-v1.4", "open-chat.json")["reply"].clone();
    let session = &mut reply["result"]["session"];
    session["computer"]["id"] = json!(owner);
    session["computer"]["name"] = json!(format!("{owner} by name"));
    session["id"] = json!(id);
    decode_open(&serde_json::to_vec(&reply).unwrap()).unwrap()
}

#[test]
fn a_key_takes_the_rows_computer_runner_harness_and_session_exactly() {
    let row = row("computer-one", "qs_one");
    let key = QuickChatKey::of_row(&row);
    assert_eq!(
        (key.computer(), key.runner(), key.harness(), key.session()),
        ("computer-one", "broca", "broca", "quick-session-chat")
    );
    assert_eq!(key.pair(), ("broca".into(), "quick-session-chat".into()));
    // A list row names its chat the same way as an open receipt.
    let mut list = recording("quick-sessions-v1.4", "list.json")["reply"].clone();
    list["result"]["sessions"][0]["computer"]["id"] = json!("computer-two");
    let listed = decode_list(&serde_json::to_vec(&list).unwrap()).unwrap();
    let key = QuickChatKey::of_row(&listed.sessions[0]);
    assert_eq!(
        (key.computer(), key.runner(), key.harness(), key.session()),
        (
            "computer-two",
            "thalamus-harness",
            "opencode2",
            "quick-session-code_web"
        )
    );
}

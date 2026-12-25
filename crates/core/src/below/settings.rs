//! Tests of `crate::wire::settings` that need a page: its words, rows or controls.

use crate::wire::settings::*;
use serde_json::Value;
use serde_json::json;
use std::fs;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/config-settings-v1")
}

fn sample(name: &str) -> Value {
    serde_json::from_slice(&fs::read(root().join(name)).unwrap()).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

#[test]
fn settings_file_level_error_keeps_a_message_that_starts_with_a_path() {
    let mut resync = sample("project-watch.drop.resync.json");
    let message = "/workspace/.cortexkit/a.jsonc is not a regular file";
    resync["modules"][1]["file_error"]["code"] = json!("layer_not_regular");
    resync["modules"][1]["file_error"]["message"] = json!(message);
    let WatchEvent::Resync(held) = decode_watch(&bytes(&resync)).unwrap().unwrap() else {
        panic!("expected a replacement list")
    };
    let files = held.refused_files("a");
    assert_eq!(files[0].reason, RefusalReason::File(message.into()));
    assert!(
        crate::panes::settings::refusal_words(&files[0], "trail-club", None)
            .ends_with("was refused: /workspace/.cortexkit/a.jsonc is not a regular file.")
    );
}

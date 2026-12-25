//! Tests of `crate::wire::import_run` that need a page: its words, rows or controls.

use crate::wire::import_run::*;
use serde_json::Value;
use serde_json::json;
use std::path::PathBuf;
use subc_client_rs::CallError;

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/import-run-app-v1")
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(folder().join(name)).unwrap_or_else(|_| panic!("no sample {name}"))
}

fn sample(name: &str) -> Value {
    serde_json::from_slice(&bytes(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// Every sample file, by name.
fn samples() -> Vec<(String, Value)> {
    let mut names: Vec<String> = std::fs::read_dir(folder())
        .expect("the pinned import-run samples")
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let value = sample(&name);
            (name, value)
        })
        .collect()
}

/// A recorded refusal as the module's error.
fn refusal(body: &Value) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(
        serde_json::from_value(body.clone()).expect("a recorded refusal"),
    ))
}

fn is_refusal(reply: &Value) -> bool {
    reply.get("code").is_some()
}

#[test]
fn import_sheet_refusals_do_not_show_the_backend_message() {
    use crate::panes::import049::{launch, run};

    for (name, sample) in samples() {
        let body = &sample["replies"][0];
        if !is_refusal(body) {
            continue;
        }
        let mut reworded = body.clone();
        let sentinel = "Do not show this backend refusal.";
        reworded["message"] = json!(sentinel);
        let words = |body: &Value| match sample["request"]["method"].as_str() {
            Some("import.start") => {
                let failure = start_reply(refusal(body)).unwrap_err();
                Some(launch::refusal(&failure, &Default::default()))
            }
            Some("import.retry") => {
                let failure = retry_reply(refusal(body)).unwrap_err();
                Some(run::retry_words(&failure).to_owned())
            }
            _ => None,
        };
        if let Some(copy) = words(&reworded) {
            assert!(!copy.contains(sentinel), "{name}: {copy}");
            assert_eq!(words(body).as_deref(), Some(copy.as_str()), "{name}");
        }
    }
}

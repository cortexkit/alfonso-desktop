use std::sync::OnceLock;

use serde_json::Value;
use subc_client_rs::CallError;

/// Every recorded case.
pub fn cases() -> &'static [Value] {
    static CASES: OnceLock<Value> = OnceLock::new();
    CASES.get_or_init(|| {
        serde_json::from_str(fixture!("computer-pairing-ops-v12/cases.json")).unwrap()
    })["cases"]
        .as_array()
        .unwrap()
}

pub fn case(id: &str) -> &'static Value {
    cases()
        .iter()
        .find(|case| case["id"] == id)
        .unwrap_or_else(|| panic!("missing pairing case {id}"))
}

pub fn v17_cases() -> &'static [Value] {
    static CASES: OnceLock<Value> = OnceLock::new();
    CASES.get_or_init(|| {
        serde_json::from_str(fixture!("computer-pairing-ops-v17-pretag/cases.json")).unwrap()
    })["cases"]
        .as_array()
        .unwrap()
}

pub fn v17_case(id: &str) -> &'static Value {
    v17_cases()
        .iter()
        .find(|case| case["id"] == id)
        .unwrap_or_else(|| panic!("missing pairing case {id}"))
}

pub fn error(case: &Value) -> CallError {
    CallError::Module(serde_json::from_value(case["error"].clone()).unwrap())
}

pub fn answer(case: &Value) -> Result<Vec<u8>, CallError> {
    if let Some(reply) = case.get("reply") {
        Ok(serde_json::to_vec(reply).unwrap())
    } else {
        Err(error(case))
    }
}

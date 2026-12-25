//! Automations' recorded chat rows for programs and for reads of a program's
//! result, put in the replies Chat Views serves them in and worded as the
//! chat words them.

use alfonso_core::wire::tool_display::{Call, PinView, Read, ToolDisplay};
use occipital_lang::chat::call_words;
use serde_json::{Map, Value, json, to_value};

fn sample(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/basal-tool-views-v1.2")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn a_read_of_a_programs_result_is_worded_as_a_read_and_a_large_program_as_done() {
    let session = ("broca".into(), "alfonso:head".into());
    let writes: Vec<Value> = sample("display-writes-inline.json")
        .as_array()
        .unwrap()
        .iter()
        .map(|write| write["arguments"].clone())
        .filter(|write| write["schema_pin"].as_str().unwrap().contains(":codemode:"))
        .filter(|write| write["kind"] == "record")
        .collect();
    let calls: Vec<Call> = writes
        .iter()
        .map(|write| Call {
            key: write["call_key"].as_str().unwrap().into(),
            pin: write["schema_pin"].as_str().unwrap().into(),
            input: Default::default(),
            truncated_fields: vec![],
            facts: json!({}),
            finished_at_ms: None,
        })
        .collect();
    let served = sample("tool-views.json");
    let views: Map<String, Value> = served["views"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(pin, _)| calls.iter().any(|call| call.pin == **pin))
        .map(|(pin, view)| {
            let shape = json!({
                "provider": "basal",
                "reads": view["reads"],
                "recordSchema": view["record_schema"],
                "summary": view["summary"],
                "templateRevision": view["template_revision"],
            });
            (pin.clone(), shape)
        })
        .collect();
    let records: Map<String, Value> = writes
        .iter()
        .map(|write| {
            let key = write["call_key"].as_str().unwrap().to_owned();
            (key, json!({"detail": false, "record": write["body"]}))
        })
        .collect();

    let mut display = ToolDisplay::default();
    display.shown(&session, calls.clone());
    let read = display
        .due(0)
        .into_iter()
        .find(|read| matches!(read, Read::Views(..)))
        .expect("the calls' views are asked for");
    let reply = serde_json::to_vec(&json!({"result": {"views": views}})).unwrap();
    assert_eq!(display.landed(&read, Ok(reply)), Vec::<String>::new());
    let read = Read::Records(
        session.clone(),
        calls.iter().map(|call| call.key.clone()).collect(),
    );
    let reply = serde_json::to_vec(&json!({"result": {"calls": records, "loadingWindowMs": 5000}}))
        .unwrap();
    assert_eq!(display.landed(&read, Ok(reply)), Vec::<String>::new());

    let mut said = Vec::new();
    for (call, write) in calls.iter().zip(&writes) {
        let Some(PinView::View(view)) = display.pin(&call.pin) else {
            panic!("no view for {}", call.pin)
        };
        let record = display
            .record(&session, &call.key)
            .and_then(|held| held.record.as_ref());
        assert_eq!(record, Some(&write["body"]), "{}", call.key);
        let words = to_value(call_words(
            "codemode",
            view.summary.as_deref(),
            record,
            None,
        ))
        .unwrap();
        said.push((
            call.key.as_str(),
            words["verb"].as_str().unwrap().to_owned(),
            words["one"].as_str().unwrap().to_owned(),
            words["kind"].as_str().unwrap().to_owned(),
            write["body"]["outcome"].as_str().unwrap().to_owned(),
        ));
    }
    let row = |key: &str| {
        let (_, verb, one, kind, outcome) = said.iter().find(|row| row.0 == key).unwrap();
        [verb.as_str(), one, kind, outcome]
    };
    assert_eq!(row("program-ok"), ["Ran", "program", "command", "success"]);
    assert_eq!(
        row("program-large"),
        ["Ran", "program", "command", "success"]
    );
    assert_eq!(
        row("result-read"),
        ["Read", "result part", "read", "success"]
    );
    assert_eq!(
        row("result-missing"),
        ["Read", "result part", "read", "error"]
    );
}

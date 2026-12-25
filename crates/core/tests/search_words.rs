//! Compare Service Connections' original writes with Chat Views' recorded
//! replies. The two simultaneous searches use the same query. Only their
//! call keys distinguish the success from the refusal.

use alfonso_core::wire::tool_display::{Call, PinView, Read, ToolDisplay};
use occipital_lang::chat::call_words;
use serde_json::{Value, json, to_value};

fn sample(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/plexus-tool-views-v2")
        .join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn exchange(read: &Read, name: &str, version: &str) -> Vec<u8> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../fixtures/phone-reader-search-views-{version}"
    ));
    let mut request: Value =
        serde_json::from_slice(&std::fs::read(root.join(format!("{name}.request.json"))).unwrap())
            .unwrap();
    if matches!(read, Read::Records(..)) {
        // Model Runner is the default when Desktop omits the harness.
        assert_eq!(
            request["params"].as_object_mut().unwrap().remove("harness"),
            Some(json!("broca"))
        );
    }
    let (op, params) = read.request();
    assert_eq!(json!({"method":op.name(),"params":params}), request);
    std::fs::read(root.join(format!("{name}.json"))).unwrap()
}

#[test]
fn search_queries_follow_their_own_call_from_start_to_result_or_refusal() {
    let mut display = ToolDisplay::default();
    let session = ("broca".into(), "alfonso:head".into());
    let names = [
        "web-search-results",
        "web-search-zero",
        "web-search-refused",
        "web-search-refused-redacted",
        "code-search-results",
        "code-search-zero",
        "code-search-refused",
        "sample-web-running-success-record",
        "sample-web-running-refused-record",
    ];
    let writes = names.map(sample);
    let calls: Vec<_> = writes
        .iter()
        .map(|row| Call {
            key: row["call_key"].as_str().unwrap().into(),
            pin: row["schema_pin"].as_str().unwrap().into(),
            input: Default::default(),
            truncated_fields: vec![],
            facts: json!({}),
            finished_at_ms: None,
        })
        .collect();
    display.shown(&session, calls.clone());
    let request = Read::Views(
        vec![calls[0].pin.clone(), calls[4].pin.clone()],
        Default::default(),
    );
    assert!(
        display
            .land_bytes(&request, Ok(&exchange(&request, "01-views", "v1")))
            .is_empty()
    );
    let provider = sample("views.reply");
    let records = Read::Records(
        session.clone(),
        calls.iter().map(|c| c.key.clone()).collect(),
    );
    for (reply, expected_starts) in [
        ("02-records-running", 2),
        ("03-records-finished", 0),
        ("02-records-running", 0),
    ] {
        assert!(
            display
                .land_bytes(&records, Ok(&exchange(&records, reply, "v1")))
                .is_empty()
        );
        let mut starts = 0;
        for (call, write) in calls.iter().zip(&writes) {
            let raw = &provider["views"][&call.pin];
            let Some(PinView::View(view)) = display.pin(&call.pin) else {
                panic!("missing {}", call.pin)
            };
            assert_eq!(view.template_revision, 2);
            assert_eq!(view.summary.as_deref(), Some(&raw["summary"]));
            let (tool, now, verb) = match raw["tool"]["name"].as_str().unwrap() {
                "code_search" => ("code_search", "Searching code", "Searched code"),
                "web_search" => ("web_search", "Searching the web", "Searched the web"),
                other => panic!("unexpected tool {other}"),
            };
            let id = &call.key;
            let start = display.kept_start(&session, id);
            let record = display.record(&session, id).and_then(|r| r.record.as_ref());
            if expected_starts > 0 && id.starts_with("sample-web-running-") {
                let running = sample(&format!("{id}-start"));
                assert_eq!(running["schema_pin"], call.pin);
                assert_eq!(running["call_key"], *id);
                assert_eq!(start, Some(&running["body"]));
                assert!(record.is_none());
                assert!(
                    display
                        .accepted(&Read::Records(session.clone(), vec![id.clone()]))
                        .is_none()
                );
                starts += 1;
            } else {
                assert!(start.is_none(), "{id}");
                assert_eq!(record, Some(&write["body"]), "{id}");
            }
            let words = to_value(call_words(tool, view.summary.as_deref(), record, start)).unwrap();
            assert_eq!(words["now"], now, "{id}");
            assert_eq!(words["verb"], verb, "{id}");
            assert_eq!(words["kind"], "read");
            assert_eq!(words["what"], write["body"]["query"], "{id}");
        }
        assert_eq!(starts, expected_starts);
    }
}

#[test]
fn resumed_search_uses_its_own_stored_query_even_after_a_late_start() {
    let page = alfonso_core::wire::transcript::page(include_bytes!(
        "../../../fixtures/phone-reader-search-views-v2/00-page.json"
    ))
    .unwrap();
    assert!(page.unreadable.is_empty());
    let calls: Vec<_> = page
        .messages
        .iter()
        .flat_map(|m| &m.parts)
        .filter_map(Call::of)
        .collect();
    assert_eq!(calls.len(), 11);
    let pending = calls
        .iter()
        .find(|call| call.key == "sample-web-card-pending")
        .unwrap();
    let resumed = calls
        .iter()
        .find(|call| call.key == "sample-web-card-resume")
        .unwrap();
    assert_eq!(resumed.input.len(), 1);
    assert_eq!(resumed.input["resume_id"], "rsm_sample");
    assert_eq!(pending.pin, resumed.pin);
    // The provider records and Chat Views share call keys and the view
    // pin. The approval service's example uses its own synthetic resume id.
    let provider = |name: &str| -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/plexus-tool-views-v2.1")
            .join(format!("{name}.json"));
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    };
    let first = provider("sample-web-card-pending-record");
    let began = provider("sample-web-card-resume-start");
    let ended = provider("sample-web-card-resume-record");
    for (write, call, kind) in [
        (&first, pending, "record"),
        (&began, resumed, "start"),
        (&ended, resumed, "record"),
    ] {
        assert_eq!(write["schema_pin"], call.pin);
        assert_eq!(write["call_key"], call.key);
        assert_eq!(write["kind"], kind);
    }
    let refusal: Value = serde_json::from_str(include_str!(
        "../../../fixtures/web-search-card-wait-v1/spend-approval-pending.tool-result-v1.json"
    ))
    .unwrap();
    assert_eq!(refusal["isError"], true);
    assert_eq!(refusal["errorCode"], first["body"]["refusal"]);
    let result: Value = serde_json::from_str(include_str!(
        "../../../fixtures/web-search-card-wait-v1/resume-success.reply.json"
    ))
    .unwrap();
    assert_eq!(result["isError"], false);
    assert_eq!(
        ended["body"]["results"],
        result["structuredContent"]["results"]
            .as_array()
            .unwrap()
            .len()
    );
    let session = ("broca".into(), "alfonso:head".into());
    let mut display = ToolDisplay::default();
    display.shown(&session, calls.clone());
    let pins = Read::Views(
        vec![resumed.pin.clone(), calls[4].pin.clone()],
        Default::default(),
    );
    assert!(
        display
            .land_bytes(&pins, Ok(&exchange(&pins, "01-views", "v2")))
            .is_empty()
    );
    let read = Read::Records(
        session.clone(),
        calls.iter().map(|c| c.key.clone()).collect(),
    );
    for (reply, running) in [
        ("02-records-running", true),
        ("03-records-finished", false),
        ("02-records-running", false),
    ] {
        assert!(
            display
                .land_bytes(&read, Ok(&exchange(&read, reply, "v2")))
                .is_empty()
        );
        let failed = display
            .record(&session, &pending.key)
            .unwrap()
            .record
            .as_ref()
            .unwrap();
        assert_eq!(failed["refusal"], "spend_approval_pending");
        assert_eq!(failed["retryable"], true);
        assert_eq!(failed, &first["body"]);
        let start = display.kept_start(&session, &resumed.key);
        let stored = display
            .record(&session, &resumed.key)
            .and_then(|r| r.record.as_ref());
        assert_eq!(start.is_some(), running);
        assert_eq!(stored.is_some(), !running);
        assert_eq!(
            stored.or(start),
            Some(if running {
                &began["body"]
            } else {
                &ended["body"]
            })
        );
        if let Some(record) = stored {
            assert_eq!(record["outcome"], "success");
            assert_eq!(record["results"], 2);
        }
        let Some(PinView::View(view)) = display.pin(&resumed.pin) else {
            panic!("missing web search view")
        };
        let views = provider("views.reply");
        let expected = &views["views"][&resumed.pin];
        assert_eq!(view.summary.as_deref(), Some(&expected["summary"]));
        assert_eq!(
            view.template_revision,
            expected["template_revision"].as_u64().unwrap()
        );
        let words = to_value(call_words(
            "web_search",
            view.summary.as_deref(),
            stored,
            start,
        ))
        .unwrap();
        assert_eq!(words["what"], "recent public library opening times");
        assert_eq!(words["what"], failed["query"]);
    }
}

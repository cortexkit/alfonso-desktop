//! A tool view can name reads for the open page. Loading the tool's chat
//! row can fetch the templates, but must not ask for those reads.

use alfonso_core::wire::tool_display::{
    Call, Display, PinView, Read, ToolDisplay, ViewAnswer, page_reads, views,
};
use alfonso_core::wire::transcript;
use serde_json::{Value, json};

fn sample(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/phone-reader-view-read-v2")
            .join(format!("{name}.json")),
    )
    .unwrap()
}

fn check_request(name: &str, read: &Read) {
    let (op, params) = read.request();
    let expected: Value = serde_json::from_slice(&sample(&format!("{name}.request"))).unwrap();
    assert_eq!(json!({"method":op.name(), "params":params}), expected);
}

#[test]
fn a_chat_row_never_requests_its_pages_named_reads() {
    let key = ("broca".into(), "alfonso:head".into());
    let page = transcript::page(&sample("01-page")).unwrap();
    let message = page.messages.iter().find(|m| m.message_id == "m2").unwrap();
    let call = message.parts.iter().find_map(Call::of).unwrap();
    assert_eq!(call.key, "ck_tests");
    let mut display = ToolDisplay::default();
    display.shown(&key, vec![call.clone()]);
    let first = display.due(0);
    assert_eq!(first.len(), 1);
    check_request("10-views", &first[0]);
    assert!(display.landed(&first[0], Ok(sample("10-views"))).is_empty());
    let Some(PinView::View(view)) = display.pin(&call.pin) else {
        panic!("missing call view")
    };
    let names: Vec<_> = view
        .reads
        .iter()
        .filter_map(|read| read["name"].as_str())
        .collect();
    assert_eq!(names, ["output", "files", "summary", "slow", "audit"]);
    assert_eq!(
        view.reads.len(),
        6,
        "the unnamed declaration is not a sixth request"
    );
    let row = view.row.clone().unwrap();
    let page = view.page.clone().unwrap();
    let due = display.due(0);
    assert_eq!(due.len(), 3);
    for (name, digest) in [("11-template-row", row), ("12-template-page", page)] {
        let read = Read::Template(digest);
        assert!(due.contains(&read));
        check_request(name, &read);
        let bytes = sample(name);
        let doc: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(doc["result"]["template"]["reads"], json!([]));
        assert!(display.landed(&read, Ok(bytes)).is_empty());
    }
    assert!(due.contains(&Read::Records(key.clone(), vec![call.key.clone()])));
    assert!(matches!(
        display.row(&key, &call, 0, "UTC"),
        Display::Rich { .. }
    ));
    assert!(display.due(0).is_empty());
}

#[test]
fn the_open_page_names_the_stored_call_and_only_its_declared_reads() {
    let chat = ("broca".into(), "alfonso:head".into());
    let page = transcript::page(&sample("01-page")).unwrap();
    let offered = views(&sample("10-views")).unwrap();
    for (id, checks) in [
        (
            "m2",
            &[
                ("output", "02-read-record-ids"),
                ("files", "03-read-input-ids"),
                ("summary", "05-ids-absent"),
                ("slow", "07-provider-unavailable"),
                ("audit", "08-provider-refused"),
            ][..],
        ),
        ("m4", &[("output", "09-call-running")][..]),
    ] {
        let message = page.messages.iter().find(|m| m.message_id == id).unwrap();
        let call = message.parts.iter().find_map(Call::of).unwrap();
        let ViewAnswer::Kept(PinView::View(view)) = &offered.values[&call.pin] else {
            panic!("the recorded call has no page");
        };
        let names = page_reads::names(view);
        assert_eq!(names.len(), 5);
        for &(name, file) in checks {
            let read = names.iter().find(|n| n.as_str() == name).unwrap();
            let (op, params) = read.request(&chat, &message.message_id, &call.key);
            let expected: Value =
                serde_json::from_slice(&sample(&format!("{file}.request"))).unwrap();
            assert_eq!(
                json!({"method":op.name(),"params":params}),
                expected,
                "{file}"
            );
        }
        // These recorded requests deliberately target an undeclared name or a different message.
        for file in ["04-not-declared.request", "06-not-in-message.request"] {
            let probe: Value = serde_json::from_slice(&sample(file)).unwrap();
            assert!(!names.iter().any(
                |name| name.request(&chat, &message.message_id, &call.key).1 == probe["params"]
            ));
        }
        let mut row_only = view.clone();
        row_only.page = None;
        assert!(page_reads::names(&row_only).is_empty());
        let mut duplicate = view.clone();
        duplicate.reads.push(view.reads[0].clone());
        assert!(page_reads::names(&duplicate).is_empty());
        let mut malformed = view.clone();
        for bad in ["1", "Upper", "with space", "", &"a".repeat(65)] {
            malformed.reads[0]["name"] = bad.into();
            assert!(page_reads::names(&malformed).is_empty(), "{bad}");
        }
        malformed.reads[0]["name"] = format!("a{}", "_1".repeat(31) + "0").into();
        assert_eq!(page_reads::names(&malformed).len(), 5);
    }
}

#[test]
fn the_page_keeps_every_success_shape_distinct_from_a_missing_or_pending_read() {
    use page_reads::{Answer, answer};
    for file in ["02-read-record-ids", "03-read-input-ids"] {
        let raw = sample(file);
        let expected = serde_json::from_slice::<Value>(&raw).unwrap()["result"].clone();
        assert!(expected.is_object());
        assert_eq!(answer(Ok(raw)), Answer::Ready(expected));
    }
    for value in [
        Value::Null,
        json!(false),
        json!(0),
        json!(""),
        json!(["one", "two"]),
    ] {
        let body = serde_json::to_vec(&json!({"result":value})).unwrap();
        assert_eq!(
            answer(Ok(body)).projection(),
            json!({"status":"ready", "value":value})
        );
    }
    for raw in [
        r#"{}"#,
        r#"{"result":null,"result":false}"#,
        r#"{"result":true,"error":{}}"#,
    ] {
        assert!(!matches!(
            answer(Ok(raw.as_bytes().to_vec())),
            Answer::Ready(_)
        ));
    }
}

#[test]
fn only_the_retryable_recordings_keep_the_page_read_pending() {
    use page_reads::{Answer, answer};
    use subc_client_rs::CallError;
    for (file, expected) in [
        (
            "04-not-declared",
            Answer::Failed("read_not_declared".into()),
        ),
        ("05-ids-absent", Answer::IdsAbsent),
        ("06-not-in-message", Answer::Failed("not_found".into())),
        ("07-provider-unavailable", Answer::Unavailable),
        ("08-provider-refused", Answer::Failed("read_refused".into())),
        ("09-call-running", Answer::Unavailable),
    ] {
        let error = serde_json::from_slice(&sample(file)).unwrap();
        let result = answer(Err(CallError::Module(error)));
        assert_eq!(result, expected, "{file}");
        let view = result.projection();
        if result == Answer::Unavailable {
            assert!(view.is_null());
        } else {
            let raw: Value = serde_json::from_slice(&sample(file)).unwrap();
            assert_eq!(view, json!({"status":"failed", "code":raw["code"]}));
        }
    }
}

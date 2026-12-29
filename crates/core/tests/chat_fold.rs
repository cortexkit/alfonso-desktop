//! Replay Chat Views' examples through the same Rust library Desktop links.
//! Chat Views supplies wording and quote matching; Alfonso Rules owns rows.

use occipital_lang::chat::{self, Words};
use serde_json::{Value, from_str, from_value, to_value};

/// Replay the service's own transcript, view and two successive replies.
/// The same command tool can describe a read or a build, so the tool's
/// name alone cannot tell the reader what happened.
#[test]
fn a_served_summary_uses_the_record_in_place_of_the_start() {
    use alfonso_core::wire::tool_display::{Call, PinView, Read, ToolDisplay};
    use alfonso_core::wire::transcript::{Part, page_messages};
    use serde_json::{from_slice, json};

    macro_rules! served {
        ($file:literal) => {
            &include_bytes!(concat!(
                "../../../fixtures/phone-reader-view-summary-v1/",
                $file
            ))[..]
        };
    }
    let messages = page_messages(served!("01-page.json"));
    let calls: Vec<_> = messages
        .iter()
        .flat_map(|m| &m.parts)
        .filter_map(|part| {
            let Part::Tool { tool, .. } = part else {
                return None;
            };
            Some((tool, Call::of(part).unwrap()))
        })
        .collect();
    assert_eq!(calls.len(), 2);
    let key = ("broca".to_owned(), "alfonso:head".to_owned());
    let mut display = ToolDisplay::default();
    let views = Read::Views(vec![calls[0].1.pin.clone()], Default::default());
    let check = |read: &Read, input: &[u8]| {
        let (op, params) = read.request().unwrap();
        let recorded = from_slice::<Value>(input).unwrap();
        assert_eq!(json!({"method":op.name(), "params":params}), recorded);
    };
    check(&views, served!("02-views.request.json"));
    assert!(
        display
            .land_bytes(&views, Ok(served!("02-views.json")))
            .is_empty()
    );
    let restored = display
        .accepted(&views)
        .expect("the summary belongs to the cached view");
    let mut reopened = ToolDisplay::default();
    assert!(reopened.land_bytes(&views, Ok(&restored)).is_empty());
    assert_eq!(reopened.pin(&calls[0].1.pin), display.pin(&calls[0].1.pin));
    let expected: Value = from_slice(served!("05-words.json")).unwrap();
    for (name, records) in [
        ("03-records-started", served!("03-records-started.json")),
        ("04-records-one-ended", served!("04-records-one-ended.json")),
    ] {
        assert!(display.land_records(&key, records).is_empty());
        for (tool, call) in &calls {
            let Some(PinView::View(view)) = display.pin(&call.pin) else {
                panic!("missing view")
            };
            let record = display
                .record(&key, &call.key)
                .and_then(|row| row.record.as_ref());
            let start = display.kept_start(&key, &call.key);
            assert_ne!(record.is_some(), start.is_some());
            let actual = chat::call_words(tool, view.summary.as_deref(), record, start);
            assert_eq!(
                to_value(actual).unwrap(),
                expected[name][&call.key],
                "{name}: {}",
                call.key
            );
        }
    }
}

fn cases() -> Value {
    from_str(include_str!("../../../fixtures/chat-fold-v6/cases.json")).unwrap()
}

fn words(request: &Value) -> Words {
    chat::call_words(
        request["tool"].as_str().unwrap(),
        request.get("summary"),
        request.get("record"),
        request.get("start"),
    )
}

#[test]
fn the_same_records_produce_the_same_words_and_quotes() {
    let data = cases();
    let list = |key: &str| data[key].as_array().unwrap();
    assert_eq!(list("words").len(), 6);
    for case in list("words") {
        let actual = words(&case["request"]);
        assert_eq!(to_value(actual).unwrap(), case["words"], "{}", case["name"]);
    }
    assert_eq!(list("quotes").len(), 2);
    for case in list("quotes") {
        let messages: Vec<_> = from_value(case["messages"].clone()).unwrap();
        let hidden = chat::hidden_quotes(&messages);
        assert_eq!(
            to_value(hidden).unwrap(),
            case["hidden"],
            "{}",
            case["name"]
        );
    }
}

#[path = "chat_fold/entries.rs"]
mod entries;

#[test]
fn the_open_chats_activity_line_uses_the_same_words_as_the_phone() {
    let check = |input: &str| {
        let call: Value = from_str(input).unwrap();
        let request = from_str(call["request"]["request_json"].as_str().unwrap()).unwrap();
        let actual = words(&request);
        assert_eq!(
            to_value(&actual).unwrap(),
            from_str::<Value>(call["response"].as_str().unwrap()).unwrap()
        );
        actual
    };
    check(include_str!(
        "../../../fixtures/chat-words-v31/chat-call-words-record-over-start.json"
    ));
    let actual = check(include_str!(
        "../../../fixtures/chat-words-v31/chat-call-words.json"
    ));
    for (input, expected) in [
        (
            include_str!("../../../fixtures/chat-words-v31/chat-moving-line-running.json"),
            Some(&actual),
        ),
        (
            include_str!("../../../fixtures/chat-words-v31/chat-moving-line-thinking.json"),
            None,
        ),
    ] {
        let case: Value = from_str(input).unwrap();
        let held: Value = from_str(case["request"]["words_json"].as_str().unwrap()).unwrap();
        assert_eq!(held, to_value(expected).unwrap());
        let line = chat::moving_line(expected);
        assert_eq!(
            to_value(line).unwrap(),
            from_str::<Value>(case["response"].as_str().unwrap()).unwrap()
        );
    }
}

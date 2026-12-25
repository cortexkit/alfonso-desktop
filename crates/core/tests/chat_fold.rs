//! Replay Chat Views' examples through the same Rust library Desktop links.
//! An update replaces a suffix of the chat; the prefix is still on screen.

use occipital_lang::chat::{self, Fold, Words};
use serde_json::{Value, from_str, from_value, to_value};

/// Replay the service's own transcript, view and two successive replies.
/// The same command tool can describe a read or a build, so the tool's
/// name alone cannot tell the reader what happened.
#[test]
fn a_served_summary_uses_the_record_in_place_of_the_start() {
    use alfonso_core::wire::tool_display::{Call, PinView, Read, ToolDisplay};
    use alfonso_core::wire::transcript::{Part, page};
    use serde_json::{from_slice, json};

    macro_rules! served {
        ($file:literal) => {
            &include_bytes!(concat!(
                "../../../fixtures/phone-reader-view-summary-v1/",
                $file
            ))[..]
        };
    }
    let transcript = page(served!("01-page.json")).unwrap();
    let calls: Vec<_> = transcript
        .messages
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
    display.shown(&key, calls.iter().map(|(_, c)| c.clone()).collect());
    let views = Read::Views(vec![calls[0].1.pin.clone()], Default::default());
    let records = Read::Records(
        key.clone(),
        calls.iter().map(|(_, c)| c.key.clone()).collect(),
    );
    let check = |read: &Read, input: &[u8]| {
        let (op, params) = read.request();
        let mut recorded = from_slice::<Value>(input).unwrap();
        if matches!(read, Read::Records(..)) {
            // Chat Views defaults to Model Runner. The recording names it
            // explicitly; Desktop omits it, as for the transcript page.
            assert_eq!(recorded["params"]["harness"], "broca");
            recorded["params"]
                .as_object_mut()
                .unwrap()
                .remove("harness");
        }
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
    for (name, request, response) in [
        (
            "03-records-started",
            served!("03-records-started.request.json"),
            served!("03-records-started.json"),
        ),
        (
            "04-records-one-ended",
            served!("04-records-one-ended.request.json"),
            served!("04-records-one-ended.json"),
        ),
    ] {
        check(&records, request);
        assert!(display.land_bytes(&records, Ok(response)).is_empty());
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
fn the_same_rows_and_call_records_produce_the_same_items_words_and_quotes() {
    let data = cases();
    let list = |key: &str| data[key].as_array().unwrap();
    assert_eq!(list("items").len(), 17);
    for case in list("items") {
        let facts = from_value(case["facts"].clone()).unwrap();
        let items = chat::items(&case["row"], facts);
        assert_eq!(to_value(items).unwrap(), case["items"], "{}", case["name"]);
    }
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

#[test]
fn each_change_replaces_only_the_published_suffix_and_renames_the_same_stretches() {
    let data = cases();
    let cases = data["folds"].as_array().unwrap();
    assert_eq!(cases.len(), 27);
    let mut count = 0;
    for case in cases {
        let mut fold = Fold::new(from_value(case["settings"].clone()).unwrap());
        let mut entries = Vec::<Value>::new();
        let steps = case["steps"].as_array().unwrap();
        assert!(!steps.is_empty());
        for (i, step) in steps.iter().enumerate() {
            let change = from_value(step["change"].clone()).unwrap();
            let update = to_value(fold.update(change)).unwrap();
            assert_eq!(update, step["update"], "{} step {i}", case["name"]);
            let from = usize::try_from(update["from"].as_u64().unwrap()).unwrap();
            assert!(from <= entries.len(), "{} step {i}", case["name"]);
            entries.truncate(from);
            entries.extend_from_slice(update["entries"].as_array().unwrap());
            count += 1;
        }
    }
    assert_eq!(count, 41);
}

fn stretches(entries: &[Value]) -> Vec<&str> {
    entries
        .iter()
        .filter(|entry| entry["type"] == "stretch")
        .map(|entry| entry["id"].as_str().unwrap())
        .collect()
}

/// Each chat pane remembers which groups the person opened or closed.
/// Check that the library's edits let it preserve those choices after a merge.
#[test]
fn a_merge_keeps_an_explicit_choice_or_follows_only_the_first_rename() {
    let data = cases();
    let cases = data["picks"].as_array().unwrap();
    assert_eq!(cases.len(), 4);
    for case in cases {
        let input = data["folds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == case["fold"])
            .unwrap();
        let mut fold = Fold::new(from_value(input["settings"].clone()).unwrap());
        let mut entries = Vec::new();
        let at = usize::try_from(case["step"].as_u64().unwrap()).unwrap();
        let steps = input["steps"].as_array().unwrap();
        for (i, step) in steps[..=at].iter().enumerate() {
            let update =
                to_value(fold.update(from_value(step["change"].clone()).unwrap())).unwrap();
            if i == at {
                assert_eq!(to_value(stretches(&entries)).unwrap(), case["before"]);
            }
            entries.truncate(usize::try_from(update["from"].as_u64().unwrap()).unwrap());
            entries.extend_from_slice(update["entries"].as_array().unwrap());
            if i != at {
                continue;
            }
            let renamed = update["renamed"].as_array().unwrap();
            let picks = case["picks"].as_object().unwrap();
            let mut kept = serde_json::Map::new();
            for id in stretches(&entries) {
                // Look up the first predecessor *before* checking for a
                // choice. No choice means use the chat detail level's default.
                let choice = picks.get(id).or_else(|| {
                    let first = renamed.iter().find(|row| row["to"] == id)?;
                    picks.get(first["from"].as_str().unwrap())
                });
                if let Some(choice) = choice {
                    kept.insert(id.into(), choice.clone());
                }
            }
            assert_eq!(Value::Object(kept), case["after"], "{}", case["name"]);
        }
    }
}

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

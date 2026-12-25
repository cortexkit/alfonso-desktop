use alfonso_core::wire::transcript::{Part, exact_message, page};

fn replay(short: &[u8], full: &[u8], bytes: u64, failed: bool) {
    let rows = page(short).unwrap();
    assert!(rows.unreadable.is_empty());
    assert_eq!(rows.messages.len(), 4);
    let row = &rows.messages[1];
    let [
        Part::Tool {
            tool,
            output_bytes,
            content,
            is_error,
            ..
        },
    ] = row.parts.as_slice()
    else {
        panic!("missing call")
    };
    assert_eq!(tool, "work");
    assert_eq!(*output_bytes, Some(bytes));
    assert_eq!(*is_error, failed.then_some(true));
    assert!(content.is_none());
    let exact = exact_message(full, &row.message_id).unwrap();
    assert!(exact.unavailable.is_none());
    let [
        Part::Tool {
            tool,
            content: Some(text),
            is_error,
            output_bytes,
            ..
        },
    ] = exact.message.parts.as_slice()
    else {
        panic!("missing result")
    };
    assert_eq!(tool, "work");
    assert_eq!(*is_error, Some(failed));
    assert_eq!(*output_bytes, Some(bytes));
    assert_eq!(text.len() as u64, bytes);
    let served: serde_json::Value = serde_json::from_slice(full).unwrap();
    assert_eq!(
        served["result"]["messages"][0]["parts"][0]["content"].as_str(),
        Some(text.as_str())
    );
    assert_eq!(text.contains("tool_result_too_large"), failed);
    assert_eq!(
        text.ends_with("[The runner cut this result: 1 more lines (65537 bytes) were left out.]"),
        !failed
    );
}

#[test]
fn shortened_text_is_not_a_failure() {
    replay(
        include_bytes!("../../../fixtures/phone-reader-tool-result-cut-v1/01-cut-on-page.json"),
        include_bytes!("../../../fixtures/phone-reader-tool-result-cut-v1/02-cut-on-exact.json"),
        2071,
        false,
    );
}

/// Since runner contract 0.10.43 the runner's note always starts a line of
/// its own: it follows kept text that already ends a line directly, and gets
/// a line break of its own after kept text that doesn't. The served text must
/// reach the app byte for byte, still read as a call that succeeded, with the
/// byte count measuring that text.
fn replay_own_line(short: &[u8], full: &[u8], kept: &str, note: &str) {
    let rows = page(short).unwrap();
    assert!(rows.unreadable.is_empty());
    assert_eq!(rows.messages.len(), 4);
    let row = &rows.messages[1];
    assert_eq!(row.ordinal, Some(2));
    let [
        Part::Tool {
            tool,
            output_bytes,
            content,
            is_error,
            ..
        },
    ] = row.parts.as_slice()
    else {
        panic!("missing call")
    };
    assert_eq!(tool, "work");
    assert_eq!(*is_error, None);
    assert!(content.is_none());
    let listed = *output_bytes;
    let exact = exact_message(full, &row.message_id).unwrap();
    assert!(exact.unavailable.is_none());
    let [
        Part::Tool {
            tool,
            content: Some(text),
            is_error,
            output_bytes,
            ..
        },
    ] = exact.message.parts.as_slice()
    else {
        panic!("missing result")
    };
    assert_eq!(tool, "work");
    assert_eq!(*is_error, Some(false));
    let served: serde_json::Value = serde_json::from_slice(full).unwrap();
    assert_eq!(
        served["result"]["messages"][0]["parts"][0]["content"].as_str(),
        Some(text.as_str())
    );
    assert_eq!(*text, format!("{kept}{note}"));
    assert_eq!(text.lines().last(), Some(note));
    assert_eq!(text.matches("[The runner cut this result: ").count(), 1);
    assert_eq!(*output_bytes, Some(text.len() as u64));
    assert_eq!(listed, *output_bytes);
}

#[test]
fn note_after_a_whole_line_follows_it_directly() {
    replay_own_line(
        include_bytes!("../../../fixtures/phone-reader-tool-result-cut-v2/01-cut-on-page.json"),
        include_bytes!("../../../fixtures/phone-reader-tool-result-cut-v2/02-cut-on-exact.json"),
        &"\n".repeat(2000),
        "[The runner cut this result: 1 more line (65537 bytes) was left out.]",
    );
}

#[test]
fn note_after_part_of_a_line_starts_a_line() {
    replay_own_line(
        include_bytes!("../../../fixtures/phone-reader-tool-result-cut-v2/03-cut-line-page.json"),
        include_bytes!("../../../fixtures/phone-reader-tool-result-cut-v2/04-cut-line-exact.json"),
        &format!("{}\n", "x".repeat(51_200)),
        "[The runner cut this result: 0 more lines (1 byte) were left out.]",
    );
}

#[test]
fn discarded_text_remains_a_failure() {
    replay(
        include_bytes!("../../../fixtures/phone-reader-tool-result-cut-v1/03-cut-off-page.json"),
        include_bytes!("../../../fixtures/phone-reader-tool-result-cut-v1/04-cut-off-exact.json"),
        216,
        true,
    );
}

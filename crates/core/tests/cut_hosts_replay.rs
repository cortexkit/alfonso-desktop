//! Chat Views' replies for tool results that the runner cut before the model
//! saw them, on OpenCode 2, Pi, Claude Code and Antigravity
//! (`fixtures/phone-reader-tool-result-cut-hosts-v2`). A page row names the
//! call without its result; the exact read of that message carries the text
//! the model was given, which ends with the runner's note saying what was
//! left out. Desktop's reader must hand that text on unchanged and keep a
//! failed call failed.

use alfonso_core::wire::transcript::{Part, exact_message, page};
use serde_json::Value;

const NOTE: &str = "[The runner cut this result: ";

/// How the host handed the result to the model.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Plain text: the note is the result's last line.
    Text,
    /// Claude Code passes a provider's refusal to the model as the JSON it
    /// received, so the note ends the JSON's `message` instead.
    RefusalJson,
}

struct Case {
    name: &'static str,
    page: &'static [u8],
    page_request: &'static [u8],
    exact: &'static [u8],
    exact_request: &'static [u8],
    failed: bool,
    shape: Shape,
}

macro_rules! case {
    ($page:literal, $exact:literal, $failed:expr, $shape:expr) => {
        Case {
            name: $exact,
            page: include_bytes!(concat!(
                "../../../fixtures/phone-reader-tool-result-cut-hosts-v2/",
                $page,
                ".json"
            )),
            page_request: include_bytes!(concat!(
                "../../../fixtures/phone-reader-tool-result-cut-hosts-v2/",
                $page,
                ".request.json"
            )),
            exact: include_bytes!(concat!(
                "../../../fixtures/phone-reader-tool-result-cut-hosts-v2/",
                $exact,
                ".json"
            )),
            exact_request: include_bytes!(concat!(
                "../../../fixtures/phone-reader-tool-result-cut-hosts-v2/",
                $exact,
                ".request.json"
            )),
            failed: $failed,
            shape: $shape,
        }
    };
}

/// Every case in the set, with whether the call failed as the set's README
/// says: a cut by bytes or by lines is a success, a cut error stays a
/// failure, and every Claude Code case is a failed result.
fn cases() -> Vec<Case> {
    use Shape::{RefusalJson, Text};
    vec![
        case!(
            "01-opencode2-bytes-first-page",
            "02-opencode2-bytes-first-exact",
            false,
            Text
        ),
        case!(
            "03-opencode2-lines-first-page",
            "04-opencode2-lines-first-exact",
            false,
            Text
        ),
        case!(
            "05-opencode2-error-first-page",
            "06-opencode2-error-first-exact",
            true,
            Text
        ),
        case!(
            "07-pi-idle-bytes-first-page",
            "08-pi-idle-bytes-first-exact",
            false,
            Text
        ),
        case!(
            "09-pi-idle-lines-first-page",
            "10-pi-idle-lines-first-exact",
            false,
            Text
        ),
        case!(
            "11-pi-idle-error-first-page",
            "12-pi-idle-error-first-exact",
            true,
            Text
        ),
        case!(
            "13-pi-busy-bytes-first-page",
            "14-pi-busy-bytes-first-exact",
            false,
            Text
        ),
        case!(
            "15-pi-busy-lines-first-page",
            "16-pi-busy-lines-first-exact",
            false,
            Text
        ),
        case!(
            "17-pi-busy-error-first-page",
            "18-pi-busy-error-first-exact",
            true,
            Text
        ),
        case!(
            "19-claude-code-failed-11025-first-page",
            "20-claude-code-failed-11025-first-exact",
            true,
            Text
        ),
        case!(
            "21-claude-code-failed-20000-first-page",
            "22-claude-code-failed-20000-first-exact",
            true,
            Text
        ),
        case!(
            "23-claude-code-refusal-first-page",
            "24-claude-code-refusal-first-exact",
            true,
            RefusalJson
        ),
        case!(
            "25-claude-code-fallback-first-page",
            "26-claude-code-fallback-first-exact",
            true,
            RefusalJson
        ),
        case!(
            "27-antigravity-bytes-first-page",
            "28-antigravity-bytes-first-exact",
            false,
            Text
        ),
        case!(
            "29-antigravity-error-first-page",
            "30-antigravity-error-first-exact",
            true,
            Text
        ),
    ]
}

/// The one tool call among a message's parts, as
/// `(output_bytes, content, is_error)`.
fn only_call(parts: &[Part], name: &str) -> (Option<u64>, Option<String>, Option<bool>) {
    let calls: Vec<_> = parts
        .iter()
        .filter_map(|part| match part {
            Part::Tool {
                output_bytes,
                content,
                is_error,
                ..
            } => Some((*output_bytes, content.clone(), *is_error)),
            _ => None,
        })
        .collect();
    let [call] = calls.as_slice() else {
        panic!("{name}: expected one tool call, found {}", calls.len())
    };
    call.clone()
}

/// The `content` of the one tool part in the served exact read, as the JSON
/// carries it, to compare the decoded text against byte for byte.
fn served_content(exact: &[u8], name: &str) -> String {
    let served: Value = serde_json::from_slice(exact).unwrap();
    let parts = served["result"]["messages"][0]["parts"].as_array().unwrap();
    let tools: Vec<_> = parts.iter().filter(|p| p["type"] == "tool").collect();
    let [tool] = tools.as_slice() else {
        panic!("{name}: the served message should hold one tool part")
    };
    tool["content"].as_str().unwrap().to_owned()
}

/// The note is the text's last line: a line break comes right before it and
/// nothing follows it.
fn note_ends_on_its_own_line(text: &str, name: &str) {
    let at = text
        .find(NOTE)
        .unwrap_or_else(|| panic!("{name}: no note in {text:?}"));
    assert_eq!(text.matches(NOTE).count(), 1, "{name}: one note");
    assert!(at > 0, "{name}: the note follows the kept text");
    assert_eq!(
        &text[at - 1..at],
        "\n",
        "{name}: the note starts its own line"
    );
    let note = &text[at..];
    assert!(!note.contains('\n'), "{name}: the note is one line");
    assert!(
        note.ends_with(" left out.]"),
        "{name}: the note ends the text"
    );
}

fn replay(case: &Case) {
    let name = case.name;
    let rows = page(case.page).unwrap_or_else(|e| panic!("{name}: page: {e}"));
    assert!(rows.unreadable.is_empty(), "{name}: {:?}", rows.unreadable);
    let page_request: Value = serde_json::from_slice(case.page_request).unwrap();
    let exact_request: Value = serde_json::from_slice(case.exact_request).unwrap();
    assert_eq!(page_request["method"], "session.transcript_page");
    assert_eq!(exact_request["method"], "session.transcript_page");
    assert_eq!(
        page_request["params"]["harness"],
        exact_request["params"]["harness"]
    );

    // The page names the call, its size and a failure, but not its result.
    let holding: Vec<_> = rows
        .messages
        .iter()
        .filter(|m| m.parts.iter().any(|p| matches!(p, Part::Tool { .. })))
        .collect();
    let [row] = holding.as_slice() else {
        panic!("{name}: one message on the page should hold the call")
    };
    let ordinal = exact_request["params"]["messageOrdinal"].as_u64();
    assert_eq!(
        row.ordinal, ordinal,
        "{name}: the exact read asks for that row"
    );
    let (row_bytes, row_content, row_error) = only_call(&row.parts, name);
    assert!(row_content.is_none(), "{name}: a page row has no content");
    assert_eq!(
        row_error,
        case.failed.then_some(true),
        "{name}: page failure"
    );
    assert!(row_bytes.is_some(), "{name}: the page gives the size");

    let exact = exact_message(case.exact, &row.message_id)
        .unwrap_or_else(|e| panic!("{name}: exact read: {e}"));
    assert!(
        exact.unavailable.is_none(),
        "{name}: {:?}",
        exact.unavailable
    );
    assert_eq!(exact.message.ordinal, row.ordinal);
    let (bytes, content, is_error) = only_call(&exact.message.parts, name);
    assert_eq!(is_error, Some(case.failed), "{name}: exact failure");
    assert_eq!(bytes, row_bytes, "{name}: same size on page and exact read");
    let text = content.unwrap_or_else(|| panic!("{name}: the exact read has no content"));
    assert_eq!(
        text,
        served_content(case.exact, name),
        "{name}: content kept"
    );
    assert_eq!(
        Some(text.len() as u64),
        bytes,
        "{name}: size of the content"
    );

    match case.shape {
        Shape::Text => note_ends_on_its_own_line(&text, name),
        Shape::RefusalJson => {
            // In the text the model got, the note sits inside a JSON string,
            // after an escaped line break rather than a real one.
            let at = text.find(NOTE).unwrap();
            assert_eq!(&text[at - 2..at], "\\n", "{name}: escaped line break");
            let refusal: Value = serde_json::from_str(&text)
                .unwrap_or_else(|e| panic!("{name}: the result is JSON: {e}"));
            assert_eq!(refusal["outcome"], "provider_error");
            let message = refusal["message"].as_str().unwrap();
            note_ends_on_its_own_line(message, name);
        }
    }
}

#[test]
fn every_host_keeps_the_cut_result_and_its_failure() {
    let cases = cases();
    assert_eq!(cases.len(), 15);
    assert_eq!(cases.iter().filter(|c| c.failed).count(), 8);
    for case in &cases {
        replay(case);
    }
}

#[test]
fn claude_code_fallback_is_the_result() {
    let fallback = cases()
        .into_iter()
        .find(|c| c.name == "26-claude-code-fallback-first-exact")
        .unwrap();
    let exact = exact_message(fallback.exact, "msg_tool").unwrap();
    let (_, content, is_error) = only_call(&exact.message.parts, fallback.name);
    assert_eq!(is_error, Some(true));
    let refusal: Value = serde_json::from_str(&content.unwrap()).unwrap();
    assert_eq!(refusal["code"], "echo_refused");
    assert_eq!(refusal["detail"], Value::Null);
    let message = refusal["message"].as_str().unwrap();
    let (said, note) = message.split_once('\n').unwrap();
    assert_eq!(said, "The tool's error message was too long to show.");
    assert!(note.starts_with(NOTE), "{note:?}");
}

//! A runner numbers only the parts it announced. Replies imported from
//! another chat have no numbers, even on a page that also has a new reply.

use super::{Activity, Reading, Update, Value, drawn_calls, page};

fn replay(case: &str, harness: &str, history: bool) {
    let base = format!(
        "{}/fixtures/phone-reader-ordered-declared-v2/{case}",
        env!("CARGO_MANIFEST_DIR")
    );
    let request: Value =
        serde_json::from_slice(&std::fs::read(format!("{base}.request.json")).unwrap()).unwrap();
    assert_eq!(request["method"], "session.transcript_page");
    assert_eq!(request["params"]["harness"], harness);
    assert_eq!(request["params"]["session"], "alfonso:head");
    assert_eq!(request["params"]["acceptOrderedFrames"], true);
    let saved = page(&std::fs::read(format!("{base}.json")).unwrap()).unwrap();
    assert!(saved.unreadable.is_empty(), "{:?}", saved.unreadable);
    let mut reading = Reading::on(harness);
    let expected_id = if history {
        let [older, prompt, live] = saved.messages.as_slice() else {
            panic!("expected three rows for {case}")
        };
        assert!(older.orders.is_empty());
        assert!(prompt.orders.is_empty());
        assert_eq!(live.orders, [Some(0)]);
        None
    } else {
        let [reply] = saved.messages.as_slice() else {
            panic!("expected one reply for {case}")
        };
        assert_eq!(reply.orders, [Some(0), Some(1), Some(2)]);
        Some(reply.message_id.clone())
    };
    if history {
        let mut unattributed = saved.clone();
        assert_eq!(
            unattributed.messages[1]
                .marks
                .sent_by
                .take()
                .unwrap()
                .module,
            "conformance-owner"
        );
        let mut control = Reading::on(harness);
        control.update(Update::Page(unattributed));
        control.update(Update::Activity(Activity::Idle));
        control.rest();
        assert_eq!(
            control.drawn(),
            [
                "words Reply from moved history.",
                "user Write a new reply.",
                "words Reply from the live turn."
            ]
        );
    }
    reading.update(Update::Page(saved));
    reading.update(Update::Activity(Activity::Idle));
    reading.rest();
    if let Some(id) = expected_id {
        // The empty first text part occupies a position but draws no line.
        assert_eq!(reading.drawn(), ["words Ordered reply", "call"]);
        let calls = drawn_calls(&reading);
        assert_eq!(calls.len(), 1);
        assert_eq!(
            crate::chat::call_row::parse(&calls[0].id),
            Some((id.as_str(), "call_ordered"))
        );
    } else {
        assert_eq!(
            reading.drawn(),
            [
                "words Reply from moved history.",
                "arrival Write a new reply.",
                "words Reply from the live turn."
            ]
        );
    }
}

#[test]
fn opencode2_ordered() {
    replay("01-opencode2-page", "opencode2", false);
}
#[test]
fn opencode2_mixed() {
    replay("02-opencode2-history-page", "opencode2", true);
}
#[test]
fn pi_ordered() {
    replay("03-pi-page", "pi", false);
}
#[test]
fn pi_mixed() {
    replay("04-pi-history-page", "pi", true);
}
#[test]
fn claude_code_ordered() {
    replay("05-claude-code-page", "claude-code", false);
}
#[test]
fn claude_code_mixed() {
    replay("06-claude-code-history-page", "claude-code", true);
}

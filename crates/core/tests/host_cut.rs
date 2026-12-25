//! The runner may shorten either a successful result or an error. Read
//! the status independently and keep the exact text, including its notice.

use alfonso_core::wire::transcript::{Part, exact_message, page};
use serde_json::Value;

fn record(file: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../../fixtures/phone-reader-tool-result-cut-hosts-v1/{file}.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[test]
fn replay_each_host_page_and_exact_read() {
    let mut total = 0;
    for host in ["opencode2", "pi-idle", "pi-busy"] {
        for kind in ["bytes", "lines", "error"] {
            let prefix = format!("{host}-{kind}-first");
            let page_name = format!("{:02}-{prefix}-page", total * 2 + 1);
            let exact_name = format!("{:02}-{prefix}-exact", total * 2 + 2);
            let short = record(&page_name);
            let full = record(&exact_name);
            let asked: Value =
                serde_json::from_slice(&record(&format!("{exact_name}.request"))).unwrap();
            let raw: Value = serde_json::from_slice(&full).unwrap();
            let message = &raw["result"]["messages"][0];
            let call = &message["parts"][0];
            let text = call["content"].as_str().unwrap();
            let failed = kind == "error";
            let ordinal = if host == "opencode2" { 2 } else { 3 };
            assert_eq!(asked["method"], "session.transcript_page");
            assert_eq!(asked["params"]["messageOrdinal"], ordinal);
            assert_eq!(
                asked["params"]["harness"],
                if host == "opencode2" { host } else { "pi" }
            );
            assert_eq!(call["isError"], failed);
            assert_eq!(call["outputBytes"], text.len());
            assert!(!text.is_empty());
            let rows = page(&short).unwrap();
            assert!(rows.unreadable.is_empty(), "{prefix}");
            let calls: Vec<_> = rows
                .messages
                .iter()
                .filter(|row| row.parts.iter().any(|p| matches!(p, Part::Tool { .. })))
                .collect();
            assert_eq!(calls.len(), 1, "{prefix}");
            let row = calls[0];
            assert_eq!(row.message_id, message["messageId"].as_str().unwrap());
            let exact = exact_message(&full, &row.message_id).unwrap();
            assert!(exact.unavailable.is_none());
            for (item, expanded) in [(row, false), (&exact.message, true)] {
                assert_eq!(item.ordinal, Some(ordinal));
                assert_eq!(item.message_id, row.message_id);
                let [
                    Part::Tool {
                        tool,
                        call_key,
                        call_id,
                        output_bytes,
                        is_error,
                        content,
                        ..
                    },
                ] = item.parts.as_slice()
                else {
                    panic!("missing call for {prefix}")
                };
                assert_eq!(tool, "probe_no_properties");
                assert_eq!(call_key.as_deref(), call["callKey"].as_str());
                assert_eq!(call_id.as_deref(), Some("call_no_properties"));
                assert_eq!(*is_error, (expanded || failed).then_some(failed));
                assert_eq!(*output_bytes, Some(text.len() as u64));
                assert!(
                    content.as_deref() == expanded.then_some(text),
                    "{prefix}: content differs from original"
                );
            }
            total += 1;
        }
    }
    assert_eq!(total, 9);
}

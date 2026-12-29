use super::*;
use crate::wire::request;

macro_rules! exact_sample {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/phone-reader-exact-reads-v1/",
            $name,
            ".json"
        ))
    };
}

#[test]
fn step_log_exact_request_matches_the_recorded_bytes() {
    let key = ("opencode2".into(), "ses_head".into());
    let (_, _, body) = request(Op::OccipitalTranscriptPage, &exact_params(&key, 2));
    assert_eq!(
        body,
        fixture_bytes!("phone-reader-unreadable-part-v1/02-exact-read.request.json")
    );
}

fn assert_sample(key: Key, ordinal: u64, id: &str, expected: &[u8], reply: &[u8], failed: bool) {
    let (_, _, body) = request(Op::OccipitalTranscriptPage, &exact_params(&key, ordinal));
    assert_eq!(body, expected);
    let read = exact_message(reply, id, sentences::Language::English).unwrap();
    assert_eq!(read.unavailable, None);
    let Part::Tool {
        arguments: Some(args),
        content: Some(content),
        is_error,
        output_bytes,
        ..
    } = &read.message.parts[0]
    else {
        panic!("a whole call")
    };
    assert!(serde_json::from_str::<Value>(args).unwrap().is_object());
    assert_eq!(*is_error == Some(true), failed);
    if failed {
        assert_eq!(
            content,
            "error[E0425]: cannot find value `limit` in this scope"
        );
    } else {
        // The sample's own count is 94,000 bytes, including every line.
        assert_eq!(content.len(), 94_000);
        assert_eq!(*output_bytes, Some(content.len() as u64));
        let expected: String = (0..2000)
            .map(|line| format!("test result {line:05}: ok, 0 failed, 12 passed ...\n"))
            .collect();
        assert_eq!(content, &expected);
    }
}

#[test]
fn step_log_opencode2_exact_reads_keep_the_whole_call() {
    let key = ("opencode2".into(), "ses_head_oc2".into());
    assert_sample(
        key.clone(),
        1,
        "msg_1",
        exact_sample!("01-opencode2-long-output.request"),
        exact_sample!("01-opencode2-long-output"),
        false,
    );
    assert_sample(
        key,
        2,
        "msg_2",
        exact_sample!("02-opencode2-error.request"),
        exact_sample!("02-opencode2-error"),
        true,
    );
}

#[test]
fn step_log_pi_exact_reads_keep_the_whole_call() {
    let key = ("pi".into(), "ses_head_pi".into());
    assert_sample(
        key.clone(),
        1,
        "entry-1",
        exact_sample!("03-pi-long-output.request"),
        exact_sample!("03-pi-long-output"),
        false,
    );
    assert_sample(
        key,
        3,
        "entry-3",
        exact_sample!("04-pi-error.request"),
        exact_sample!("04-pi-error"),
        true,
    );
}

#[test]
fn step_log_broca_exact_reads_keep_the_whole_call() {
    let key = ("broca".into(), "alfonso:worker".into());
    assert_sample(
        key.clone(),
        1,
        "m1",
        exact_sample!("05-broca-long-output.request"),
        exact_sample!("05-broca-long-output"),
        false,
    );
    assert_sample(
        key,
        3,
        "m3",
        exact_sample!("06-broca-error.request"),
        exact_sample!("06-broca-error"),
        true,
    );
}

#[test]
fn step_log_unavailable_read_preserves_the_reason_and_page_arguments() {
    let key = ("broca".into(), "alfonso:worker".into());
    let (_, _, body) = request(Op::OccipitalTranscriptPage, &exact_params(&key, 5));
    assert_eq!(body, exact_sample!("07-broca-no-output-yet.request"));
    let read = exact_message(
        exact_sample!("07-broca-no-output-yet"),
        "m5",
        sentences::Language::English,
    )
    .unwrap();
    assert_eq!(
        read.unavailable.as_deref(),
        Some("matching tool result not retained or not yet recorded for bash")
    );
    assert!(
        matches!(&read.message.parts[0], Part::Tool { arguments: Some(args), content: None, output_bytes: None, .. }
        if args == r#"{"command":"cargo test --release"}"#)
    );
}

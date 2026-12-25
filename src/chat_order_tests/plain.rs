//! Chat Views' plain and ordered streams share a window but never a cursor.
use super::{Activity, Reading, Update, Value, drawn_calls, json, one_by_one, pick_the_call, rows};

fn sample(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/fixtures/phone-reader-ordered-v9/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn opening(case: &str, harness: &str) -> Reading {
    let request: Value =
        serde_json::from_slice(&sample(&format!("{case}-01-session.display_watch.request")))
            .unwrap();
    assert_eq!(request["method"], "session.display_watch");
    assert_eq!(request["params"]["harness"], harness);
    assert_eq!(request["params"]["acceptOrderedFrames"], true);
    let mut r = Reading::on(harness);
    r.watch(&[sample(&format!("{case}-02-watch-notice"))]);
    r
}

fn one_call(r: &Reading, message: &str, call: &str) {
    let calls = drawn_calls(r);
    assert_eq!(calls.len(), 1);
    assert_eq!(
        crate::chat::call_row::parse(&calls[0].id),
        Some((message, call))
    );
}

#[test]
fn antigravity_keeps_the_selected_echo_across_the_next_step_and_storage() {
    let mut r = opening("antigravity", "antigravity");
    let batch = sample("antigravity-03-watch-notice");
    let frames = one_by_one(&batch);
    assert_eq!(frames.len(), 5);
    r.watch(&frames[..2]);
    const CALL: &str = "32855fa0-699a-48c2-8dca-fc7afaa9994e";
    let key = format!("step-1/{CALL}");
    assert_eq!(
        r.drawn(),
        ["words I will echo the streamed text.", "call running"]
    );
    one_call(&r, "step-1", CALL);
    let picked = pick_the_call(&mut r);
    r.watch(&frames[2..3]);
    assert_eq!(r.drawn(), ["words I will echo the streamed text.", "call"]);
    let transcript = r.app.data.transcripts.of(&r.key).unwrap();
    let call = transcript.live.as_ref().unwrap().calls().next().unwrap();
    assert_eq!(call.call_key.as_deref(), Some(key.as_str()));
    assert_eq!(call.output_bytes, Some(14));
    r.watch(&frames[3..]);
    let expected = [
        "words I will echo the streamed text.",
        "call",
        "words The streamed echo is complete.",
    ];
    assert_eq!(r.drawn(), expected);
    assert_eq!(r.pane().ringed(), Some(picked.as_str()));
    let mut together = opening("antigravity", "antigravity");
    together.watch(&[batch]);
    assert_eq!(together.drawn(), expected);

    // The producer recorded the live turn, not a stored app page. Supply
    // the same two steps without any invented block positions.
    let saved = rows(json!([
        {"messageId":"step-1","ordinal":2,"role":"assistant","parts":[
            {"type":"text","text":"I will echo the streamed text."},
            {"type":"tool","tool":"echo","callId":CALL,"callKey":key,"outputBytes":14,"finishedAtMs":1794208800000_i64}]},
        {"messageId":"step-3","ordinal":3,"role":"assistant","parts":[
            {"type":"text","text":"\n\nThe streamed echo is complete."}]}
    ]));
    assert_eq!(saved.len(), 2);
    r.update(Update::Turns(saved));
    r.update(Update::Activity(Activity::Idle));
    r.rest();
    assert_eq!(r.drawn(), expected);
    one_call(&r, "step-1", CALL);
    assert_eq!(r.pane().ringed(), Some(picked.as_str()));
}

#[test]
fn plain_gap_freezes_the_message_and_keeps_the_selected_call() {
    let mut r = opening("plain-gap", "broca");
    let batch = sample("plain-gap-03-watch-notice");
    let frames = one_by_one(&batch);
    assert_eq!(frames.len(), 6);
    r.watch(&frames[..3]);
    assert_eq!(
        r.drawn(),
        ["words Checking the log.", "call running", "words Found the"]
    );
    let picked = pick_the_call(&mut r);
    for frame in &frames[3..] {
        r.watch(std::slice::from_ref(frame));
        assert_eq!(r.drawn(), ["call running", "words Found the"]);
        assert_eq!(r.pane().ringed(), Some(picked.as_str()));
    }
    let after = sample("plain-gap-04-watch-notice");
    r.watch(std::slice::from_ref(&after));
    assert_eq!(r.pane().ringed(), Some(picked.as_str()));
    let mut together = opening("plain-gap", "broca");
    together.watch(&[batch, after]);
    assert_eq!(
        together.drawn(),
        ["call running", "words Found the", "words Then the"]
    );
    // The recording stops mid-stream. Supply the end to release its last word.
    together.watch(&[json!({"mode":"plain","ring":"@RING@","seq":9,"frames":[
        {"seq":9,"frame":{"kind":"display_end"}}]})
    .to_string()
    .into_bytes()]);
    let mut reopened = Reading::on("broca");
    let reply: Value = serde_json::from_slice(&sample("plain-gap-baseline")).unwrap();
    reopened.watch(&[reply["result"].to_string().into_bytes()]);
    for view in [&r, &together, &reopened] {
        one_call(view, "m8", "c1");
        // A plain snapshot contains no ordering information between the
        // current passage, the frozen messages and the running tools.
        let mut actual = view.drawn();
        actual.sort();
        assert_eq!(
            actual,
            ["call running", "words Found the", "words Then the fix."]
        );
    }
}

#[test]
fn plain_expiry_keeps_streaming_the_next_call() {
    let mut r = opening("plain-oversize", "broca");
    r.watch(&[sample("plain-oversize-03-watch-notice")]);
    assert!(r.drawn().is_empty());
    r.watch(&[sample("plain-oversize-04-watch-notice")]);
    assert_eq!(r.drawn(), ["call running"]);
    one_call(&r, "m8", "c2");
}

#[test]
fn changing_modes_retires_the_previous_stream_in_both_directions() {
    // The recordings normalize each ring name to the same placeholder.
    let notice = |name: &str, ring: &str| {
        String::from_utf8(sample(&format!("{name}-watch-notice")))
            .unwrap()
            .replace("@RING@", ring)
            .into_bytes()
    };
    let mut r = Reading::on("antigravity");
    let plain = notice("plain-03", "old");
    r.watch(&[notice("plain-02", "old"), plain.clone()]);
    let expected = ["thinking Checking it.", "words Listing the folder.", "call"];
    assert_eq!(r.drawn(), expected);
    one_call(&r, "m1", "c1");
    r.watch(&[notice("mode-change-02", "ordered"), plain]);
    assert!(r.drawn().is_empty());
    let ordered=json!({"mode":"ordered","seq":3,"ring":"ordered","frames":[
        {"frame":{"kind":"block","messageID":"m2","order":0,"blockKind":"text"},"seq":2},
        {"frame":{"kind":"display","messageID":"m2","partType":"text","order":0,"chunk":"Ordered reply."},"seq":3}]}).to_string().into_bytes();
    r.watch(std::slice::from_ref(&ordered));
    assert_eq!(r.drawn(), ["words Ordered"]);
    r.watch(&[json!({"mode":"ordered","seq":4,"ring":"ordered","frames":[{"frame":{"kind":"display_end"},"seq":4}]}).to_string().into_bytes()]);
    assert_eq!(r.drawn(), ["words Ordered reply."]);
    r.watch(&[
        notice("plain-02", "new"),
        notice("plain-03", "new"),
        ordered,
    ]);
    assert_eq!(r.drawn(), expected);
}

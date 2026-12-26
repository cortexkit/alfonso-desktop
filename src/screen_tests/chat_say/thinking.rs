use super::*;

// Reopening mid-heading shows the prefix already received, even when the
// last confirmed byte is a space and the real closing marks haven't come.
#[test]
fn a_live_thinking_heading_keeps_its_format_until_saved() {
    let mut w = SayWindow::new();
    let watch = serde_json::json!({"messageId": "thinking", "role": "assistant", "parts": [
        {"type": "reasoning", "order": 0, "text": "**Designing stream state**"},
        {"type": "reasoning", "order": 1, "text": "**Implementing stream "}]});
    w.rt.update(|s, _| {
        s.data.chat_works(&w.key, true);
        s.data.chat_writes(&w.key, &watch);
    });
    frame_until(
        &mut w.rt,
        |rt| {
            rt.elements().iter().any(|e| {
                !e.exiting
                    && e.text
                        .as_deref()
                        .is_some_and(|t| t.contains("Implementing stream"))
            })
        },
        "the live Thinking heading",
    );
    let shown =
        w.rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text)
            .filter(|s| s.contains("Implementing stream"))
            .collect::<Vec<_>>();
    assert_eq!(shown, ["Implementing stream"]);
    assert!(
        top_of(&w.rt, "Designing stream state").unwrap()
            < top_of(&w.rt, "Implementing stream").unwrap()
    );
    let saved = serde_json::from_value(serde_json::json!({"messageId":"thinking", "ordinal":5,"role":"assistant","completedAtMs":5000,"parts":[
        {"type":"reasoning","text":"**Designing stream state**","partKey":"0","order":0},
        {"type":"reasoning","text":"**Implementing stream parsing**","partKey":"1","order":1}
    ]})).unwrap();
    w.rt.update(|s, _| s.data.chat_stores(&w.key, &[saved]));
    frame_until(
        &mut w.rt,
        |rt| top_of(rt, "Implementing stream parsing").is_some(),
        "the saved headings",
    );
    assert!(
        top_of(&w.rt, "Designing stream state").unwrap()
            < top_of(&w.rt, "Implementing stream parsing").unwrap()
    );
    assert!(top_of(&w.rt, "Implementing stream").is_none());
}

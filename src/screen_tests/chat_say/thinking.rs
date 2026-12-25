use super::*;

// Reopening mid-heading shows the prefix already received, even when the
// last confirmed byte is a space and the real closing marks haven't come.
#[test]
fn a_live_thinking_heading_keeps_its_format_until_saved() {
    let mut w = SayWindow::new(true);
    let watch = transcript::display(br#"{"seq":1,"frame":{"kind":"display_gap"},"blocks":[
        {"messageID":"thinking","order":0,"blockKind":"reasoning","text":"**Designing stream state**"},
        {"messageID":"thinking","order":1,"blockKind":"reasoning","text":"**Implementing stream "}]}"#).unwrap();
    w.rt.update(|s, _| {
        s.data
            .transcripts
            .apply_test(&w.key, Update::Activity(Activity::Busy));
        s.data
            .transcripts
            .apply_test(&w.key, Update::Display(watch));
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
    w.rt.update(|s, _| {
        let end = transcript::display(
            br#"{"seq":2,"frames":[{"seq":2,"frame":{"kind":"display_end"}}]}"#,
        )
        .unwrap();
        s.data.transcripts.apply_test(&w.key, Update::Display(end));
        s.data
            .transcripts
            .apply_test(&w.key, Update::Turns(vec![saved]));
    });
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

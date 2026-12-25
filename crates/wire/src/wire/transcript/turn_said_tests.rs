use super::*;
use serde_json::{Value, json};

fn matched(vouch: &str, map: Value) -> Value {
    json!({"claim":"matched", "vouchedFromMessageId":vouch, "turnSaid":map})
}

fn watch(all: &Transcripts, body: &Value) -> mpsc::UnboundedReceiver<Update> {
    let (tx, rx) = mpsc::unbounded_channel();
    let mut claim = held(all).held_copy().cloned().unwrap();
    assert_eq!(
        take_notice(
            &mut claim,
            &mut false,
            &key().1,
            &serde_json::to_vec(body).unwrap(),
            &tx
        ),
        Watch::Kept
    );
    rx
}

#[test]
fn matched_watch_without_rows_learns_speech_and_only_saves_changes() {
    let mut all = show(read(NEWEST));
    assert_eq!(held(&all).turn_end("m6"), NotEnded);
    assert_eq!(
        held(&all).turn_said("m6"),
        None,
        "turnEnds alone says nothing about speech"
    );
    let initial = cache::take_changed(&mut all);
    assert_eq!(initial.len(), 1);
    let rows = held(&all).messages.clone();
    for said in [false, true] {
        let revision = held(&all).content_revision();
        let notice = matched("m5", json!({"m6":said}));
        let mut updates = watch(&all, &notice);
        drain(&mut all, &mut updates);
        assert_eq!(
            held(&all).turn_said("m6"),
            Some(said),
            "a matched watch with no rows lost the answer"
        );
        assert_eq!(held(&all).turn_end("m6"), NotEnded);
        assert_eq!(held(&all).messages, rows);
        assert!(held(&all).content_revision() > revision);
        let saved = cache::take_changed(&mut all);
        assert_eq!(saved.len(), 1);
        assert_eq!(
            held(&reopen(saved, "changed-said")).turn_said("m6"),
            Some(said)
        );

        let revision = held(&all).content_revision();
        let mut repeated = watch(&all, &notice);
        drain(&mut all, &mut repeated);
        assert_eq!(held(&all).content_revision(), revision);
        assert!(cache::take_changed(&mut all).is_empty());
    }
}

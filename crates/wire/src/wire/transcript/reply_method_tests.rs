use super::ReplyMethod::{Say, Text, Unknown};
use super::*;
use serde_json::{Value, json};

fn pin(set: &str, name: &str) -> Vec<u8> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
    std::fs::read(format!("{root}/phone-reader-{set}/{name}.json")).unwrap()
}

fn recording(name: &str) -> Vec<u8> {
    pin("reply-method-v3", name)
}

fn read(bytes: &[u8]) -> Page {
    let read = page(bytes).unwrap();
    assert!(read.unreadable.is_empty(), "{:?}", read.unreadable);
    read
}

fn row<'a>(rows: &'a [Message], id: &str) -> &'a Message {
    rows.iter().find(|row| row.message_id == id).unwrap()
}

#[test]
fn cache_round_trip_keeps_only_retained_unknown_method_turn_answers() {
    let mut wire: Value = serde_json::from_slice(&recording("01-newest-page")).unwrap();
    wire["result"]["turnSaid"]["m12"] = true.into();
    wire["result"]["turnSaid"]["m16"] = false.into();
    wire["result"]["messages"][0]["parts"][0]["text"] = "x".repeat(550_000).into();
    let page = read(&serde_json::to_vec(&wire).unwrap());
    let claim = Held::of(&page.messages[3..], page.version.as_deref()).unwrap();
    let key = ("broca".into(), "alfonso:head".into());
    let mut all = Transcripts::default();
    all.apply_test(&key, Update::Page(page));
    all.apply_test(&key, Update::Held(Some(claim)));
    let held = all.of(&key).unwrap();
    assert_eq!(held.turn_said("m2"), Some(false));
    assert_eq!(held.turn_said("m12"), None);
    assert_eq!(held.turn_said("m16"), None);

    let [(_, bytes)]: [_; 1] = cache::take_changed(&mut all).try_into().unwrap();
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(file["turn_ends"]["said"], json!({"m6":true, "m10":false}));
    let mut opened = Transcripts::default();
    cache::restore(&mut opened, vec![serde_json::from_slice(&bytes).unwrap()]);
    let saved = opened.of(&key).unwrap();
    assert_eq!(saved.messages.len(), 13);
    assert_eq!(saved.turn_said("m2"), None);
    assert_eq!(saved.turn_said("m6"), Some(true));
    assert_eq!(saved.turn_said("m10"), Some(false));
    assert_eq!(saved.turn_end("m6"), TurnEnd::Unknown);
    for (id, method) in [("m12", Text), ("m14", Say), ("m16", Say)] {
        assert_eq!(row(&saved.messages, id).reply_method, method);
        assert_eq!(saved.turn_said(id), None);
    }
}

#[test]
fn cached_null_and_unfamiliar_methods_and_methods_on_user_rows_keep_rows_readable() {
    let key = ("broca".into(), "alfonso:head".into());
    let mut all = Transcripts::default();
    all.apply_test(&key, Update::Page(read(&recording("01-newest-page"))));
    let [(_, bytes)]: [_; 1] = cache::take_changed(&mut all).try_into().unwrap();
    let mut file: Value = serde_json::from_slice(&bytes).unwrap();
    file["messages"][0]["reply_method"] = json!("say");
    file["messages"][11]["reply_method"] = json!(null);
    file["messages"][13]["reply_method"] = json!("unfamiliar");
    let mut opened = Transcripts::default();
    cache::restore(&mut opened, vec![serde_json::from_value(file).unwrap()]);
    let saved = opened.of(&key).unwrap();
    assert_eq!(saved.messages.len(), 16);
    for id in ["m1", "m12", "m14"] {
        assert_eq!(row(&saved.messages, id).reply_method, Unknown, "{id}");
    }
}

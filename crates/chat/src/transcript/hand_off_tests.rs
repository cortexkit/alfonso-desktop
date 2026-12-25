use super::*;
use crate::wake;

const SIMPLE: &[u8] = fixture_bytes!("phone-reader-simple-hand-off-v6/01-simple-page.json");
const FULL: &[u8] = fixture_bytes!("phone-reader-simple-hand-off-v6/02-full-page.json");
const RECORDS: &[u8] = fixture_bytes!("phone-reader-simple-hand-off-v6/03-hand-off-records.json");

#[test]
fn both_views_decode_the_hand_off_marks() {
    for (bytes, ordinals) in [
        (FULL, &[1, 2, 3, 4, 5, 6, 7, 8, 9][..]),
        (SIMPLE, &[1, 3, 5, 7][..]),
    ] {
        let page = page(bytes).unwrap();
        assert!(page.unreadable.is_empty());
        assert_eq!(
            page.messages
                .iter()
                .map(|m| m.ordinal.unwrap())
                .collect::<Vec<_>>(),
            ordinals
        );
        for message in page.messages {
            let (hand_off, sent_by) = match message.ordinal.unwrap() {
                3 | 7 => (true, Some("colliculus")),
                8 => (false, Some("basal")),
                _ => (false, None),
            };
            assert_eq!(message.marks.hand_off, hand_off, "{}", message.message_id);
            assert_eq!(
                message
                    .marks
                    .sent_by
                    .as_ref()
                    .map(|sent| sent.module.as_str()),
                sent_by
            );
            assert_eq!(message.marks.notice, None);
        }
    }
}

#[test]
fn wake_records_land_on_hand_offs_in_full_and_simple_history() {
    for simple in [false, true] {
        let key = ("broca".into(), "alfonso:head".into());
        let mut chats = Transcripts::with_notice_records(true);
        chats.apply_test(&key, Update::Readable(Readable::Ready));
        let update = if simple {
            Update::SimpleOlder(page(SIMPLE).unwrap())
        } else {
            Update::Page(page(FULL).unwrap())
        };
        chats.apply_test(&key, update);
        let now = Instant::now();
        let asked = chats.begin_wakes(&key, now).unwrap();
        assert!(asked.message_ids.iter().any(|id| id == "m3"));
        assert!(asked.message_ids.iter().any(|id| id == "m7"));
        chats.apply_wakes(
            &key,
            &asked,
            Ok(wake::decode_records(RECORDS).unwrap()),
            now,
        );
        let held = chats.of(&key).unwrap();
        let rows = if simple {
            &held.simple.messages
        } else {
            &held.messages
        };
        let row = |id: &str| rows.iter().find(|row| row.message_id == id).unwrap();
        assert_eq!(
            held.hand_off_words(row("m3")),
            Some("Is the release ready to tag?")
        );
        assert_eq!(held.hand_off_words(row("m7")), None);
        assert_eq!(held.notice_records["m7"], None);
        assert!(
            held.notice_pins().is_empty(),
            "the call line needs no template"
        );
    }
}

#[test]
fn hand_off_words_require_the_mark_view_and_nonempty_string() {
    let page = page(FULL).unwrap();
    let mut marked = page.messages[2].clone();
    let mut held = Transcript::default();
    let mut record = wake::decode_records(RECORDS)
        .unwrap()
        .notices
        .unwrap()
        .remove("m3")
        .unwrap();
    record.sender = "another-voice-front".into();
    record.view = "nv1:another-voice-front:hand_off:2".into();
    marked.marks.sent_by.as_mut().unwrap().module = record.sender.clone();
    let mut unmarked = marked.clone();
    unmarked.marks.hand_off = false;
    held.notice_records
        .insert(marked.message_id.clone(), Some(record.clone()));
    assert_eq!(
        held.hand_off_words(&marked),
        Some("Is the release ready to tag?")
    );
    assert_eq!(held.hand_off_words(&unmarked), None);
    for (view, data) in [
        (
            "nv1:another-voice-front:other_view:1",
            serde_json::json!({"said": "words"}),
        ),
        ("nv1:another-voice-front:hand_off:2", serde_json::json!({})),
        (
            "nv1:another-voice-front:hand_off:2",
            serde_json::json!({"said": 1}),
        ),
        (
            "nv1:another-voice-front:hand_off:2",
            serde_json::json!({"said": ""}),
        ),
        (
            "nv1:another-voice-front:hand_off:2",
            serde_json::json!({"said": " \n"}),
        ),
    ] {
        record.view = view.into();
        record.data = data;
        held.notice_records
            .insert(marked.message_id.clone(), Some(record.clone()));
        assert_eq!(held.hand_off_words(&marked), None, "{record:?}");
    }
}

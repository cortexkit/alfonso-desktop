//! The reply method in use today need not be the one a stored message
//! used. The Simple reader has already selected its answer parts.
use super::*;
use crate::transcript::{Transcripts, TurnEnd, Update, page};
use serde_json::json;

fn recording(name: &str) -> Value {
    let path = format!(
        "{}/../../fixtures/phone-reader-reply-method-v3/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn key() -> Key {
    ("broca".into(), "alfonso:head".into())
}

fn read(value: Value) -> Transcripts {
    let page = page(&serde_json::to_vec(&value).unwrap()).unwrap();
    assert!(page.unreadable.is_empty());
    let mut held = Transcripts::default();
    held.apply_test(&key(), Update::Page(page));
    held
}

fn answers(chat: &Transcript, simple: &[Message], says: bool) -> Vec<String> {
    let held = Held {
        zone: Zone::Utc,
        now: 0,
        messages: &chat.messages,
        wakes: &chat.wakes,
        notice_records: &chat.notice_records,
        rode: &chat.notices,
        writing: &[],
        standing: &|_, _| (Standing::Checking, None),
        recipient: &|_, _| None,
        live: false,
    };
    let identity = Identity {
        transcript: Some(chat),
        ..Identity::alfonso("Sample")
    };
    let projection = Projection {
        held: &held,
        simple,
        identity: &identity,
        name_of: &|_| None,
        ask_cards: true,
        chat: None,
        marks: None,
        says,
        newest: None,
    };
    let mut seen = None;
    for cut in 0..=projection.len() {
        let (items, _) = projection.finish(&mut projection.prefix(cut), cut);
        let words = items
            .into_iter()
            .filter_map(|item| match item {
                Item::Said(said) | Item::Reply(said) => Some(said.markdown),
                _ => None,
            })
            .collect::<Vec<_>>();
        if let Some(old) = &seen {
            assert_eq!(old, &words, "split at {cut}");
        }
        seen = Some(words);
    }
    seen.unwrap()
}

const EXPECTED: [&str; 5] = [
    "Yes, it's in docs/report.md.",
    "Build passed.",
    "Two files changed: a.rs and b.rs.",
    "Two small files.",
    "Merged.",
];

#[test]
fn host_pages_always_show_normal_text_and_require_a_report_for_unmarked_replies() {
    for (with, without, final_id, expected) in [
        (
            "01-opencode2-both",
            "02-opencode2-without",
            "reader-old",
            "An earlier unstamped answer.",
        ),
        (
            "03-pi-both",
            "04-pi-without",
            "reader-old",
            "An earlier unstamped answer.",
        ),
        (
            "05-claude-code-both",
            "06-claude-code-without",
            "reader-old",
            "An earlier unstamped answer.",
        ),
        (
            "07-broca-both",
            "08-broca-without",
            "gb0c60414f970e222.18",
            "The example tool finished.",
        ),
    ] {
        for (name, opted) in [(with, true), (without, false)] {
            let path = format!(
                "{}/../../fixtures/phone-reader-turn-facts-hosts-v1/{name}",
                env!("CARGO_MANIFEST_DIR")
            );
            let request: Value =
                serde_json::from_slice(&std::fs::read(format!("{path}.request.json")).unwrap())
                    .unwrap();
            for flag in ["acceptTurnEnds", "acceptTurnSaid"] {
                assert_eq!(
                    request["params"][flag].as_bool() == Some(true),
                    opted,
                    "{name}"
                );
            }
            let key = (
                request["params"]["harness"].as_str().unwrap().to_owned(),
                request["params"]["session"].as_str().unwrap().to_owned(),
            );
            let page = page(&std::fs::read(format!("{path}.json")).unwrap()).unwrap();
            assert!(page.unreadable.is_empty(), "{name} {:?}", page.unreadable);
            let mut held = Transcripts::default();
            held.apply_test(&key, Update::Page(page));
            let chat = held.of(&key).unwrap();
            let method = |id: &str| {
                chat.messages
                    .iter()
                    .find(|m| m.message_id == id)
                    .unwrap()
                    .reply_method
            };
            assert_eq!(method(final_id), ReplyMethod::Unknown);
            assert_eq!(chat.turn_said(final_id), opted.then_some(false));
            assert_eq!(chat.turn_end(final_id) == TurnEnd::Ended, opted);
            if final_id == "reader-old" {
                assert_eq!(method("reader-say"), ReplyMethod::Say);
                assert_eq!(method("reader-text"), ReplyMethod::Text);
                assert_eq!(chat.turn_end("reader-tool") == TurnEnd::Ended, opted);
                assert_ne!(chat.turn_end("reader-text"), TurnEnd::Ended);
            }
            for says in [true, false] {
                let mut words = Vec::new();
                if final_id == "reader-old" {
                    words.push("The results are ready.");
                }
                if opted {
                    words.push(expected);
                }
                assert_eq!(answers(chat, &[], says), words, "{name} today says={says}");
            }
        }
    }
}

#[test]
fn normal_text_on_both_sides_of_a_call_is_visible_but_empty_parts_are_not() {
    let vectors: Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/chat-fold-v6/cases.json"
    ))
    .unwrap();
    let case = vectors["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "final-text-before-a-call")
        .unwrap();
    let mut row = case["row"].clone();
    row["ordinal"] = json!(1);
    let page =
        |row: &Value| read(json!({"result":{"version":"v1","turnEnds":["r5"],"messages":[row]}}));
    let held = page(&row);
    let chat = held.of(&key()).unwrap();
    assert_eq!(chat.messages[0].parts.len(), 4);
    assert_eq!(chat.turn_end("r5"), TurnEnd::Ended);
    let both = ["Running the gate.", "The gate passed."];
    assert_eq!(answers(chat, &[], true), both);
    assert!(matches!(chat.messages[0].parts[3], Part::ClosingOnly));
    row["parts"][3]
        .as_object_mut()
        .unwrap()
        .remove("closingRemoved");
    assert_eq!(answers(page(&row).of(&key()).unwrap(), &[], false), both);
    row["parts"][3] = json!({"type":"text","closingRemoved":true,"text":"Still here."});
    assert_eq!(
        answers(page(&row).of(&key()).unwrap(), &[], false),
        ["Running the gate.", "The gate passed.", "Still here."]
    );
    row.as_object_mut().unwrap().remove("replyMethod");
    assert!(answers(page(&row).of(&key()).unwrap(), &[], false).is_empty());
    let confirmed = read(json!({"result":{"turnSaid":{"r5":false},"messages":[row]}}));
    assert_eq!(
        answers(confirmed.of(&key()).unwrap(), &[], true),
        ["Running the gate.", "The gate passed.", "Still here."]
    );
}

#[test]
fn simple_pages_keep_every_passage_while_running_and_only_the_message_in_say_mode() {
    for (name, version, expected) in [
        (
            "15-text-turn-running-simple-page",
            7,
            &["Reading the log.", "The test times out. Fixing it."][..],
        ),
        (
            "16-text-turn-ended-simple-page",
            8,
            &[
                "Reading the log.",
                "The test times out. Fixing it.",
                "Fixed: the suite passes.",
                "The docs are current.",
            ][..],
        ),
    ] {
        let file = format!(
            "{}/../../fixtures/phone-reader-reply-method-v5/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let simple = page(&std::fs::read(file).unwrap()).unwrap();
        assert!(simple.unreadable.is_empty());
        assert_eq!(
            simple.version,
            Some(format!("history:{version}:incarnation:inc-a:simple:5"))
        );
        for today_says in [true, false] {
            assert_eq!(
                answers(&Transcript::default(), &simple.messages, today_says),
                expected,
                "{name}"
            );
        }
    }
}

#[test]
fn a_later_say_plan_does_not_hide_earlier_answers() {
    let chat = read(recording("14-newest-page-turn-ends"));
    let chat = chat.of(&key()).unwrap();
    assert_eq!(chat.messages.len(), 16);
    for says in [true, false] {
        assert_eq!(answers(chat, &[], says), EXPECTED);
    }
}

#[test]
fn a_split_page_cannot_promote_a_note_or_hide_an_answer() {
    let note = read(recording("02-page-split-after-say"));
    let note = note.of(&key()).unwrap();
    assert_eq!(note.turn_said("m6"), Some(true));
    assert!(answers(note, &[], false).is_empty());
    let mut chats = read(recording("03-page-split-no-say"));
    let plain = chats.of(&key()).unwrap();
    assert_eq!(plain.turn_said("m10"), Some(false));
    assert_eq!(answers(plain, &[], true), [EXPECTED[2]]);
    let mut older = page(&serde_json::to_vec(&recording("01-newest-page")).unwrap()).unwrap();
    older.messages.truncate(8);
    chats.apply_test(&key(), Update::Older(older));
    let plain = chats.of(&key()).unwrap();
    assert_eq!(plain.messages.len(), 10);
    assert_eq!(answers(plain, &[], true), EXPECTED[..3]);
}

#[test]
fn a_simple_page_needs_neither_turn_map() {
    let mut wire = recording("05-simple-page");
    wire["result"].as_object_mut().unwrap().remove("turnSaid");
    let simple = page(&serde_json::to_vec(&wire).unwrap()).unwrap();
    assert_eq!(simple.messages.len(), 10);
    assert_eq!(
        answers(&Transcript::default(), &simple.messages, true),
        EXPECTED
    );
}

#[test]
fn the_imported_answer_survives_both_views_and_a_change_of_reply_method() {
    let held = read(recording("12-imported-newest-page"));
    let chat = held.of(&key()).unwrap();
    let simple = page(&serde_json::to_vec(&recording("13-imported-simple-page")).unwrap()).unwrap();
    assert!(simple.unreadable.is_empty());
    assert_eq!(simple.messages.len(), 2);
    assert_eq!(chat.turn_said("m2"), Some(false));
    for says in [true, false] {
        assert_eq!(answers(chat, &[], says), [EXPECTED[0]]);
        assert_eq!(
            answers(&Transcript::default(), &simple.messages, says),
            [EXPECTED[0]]
        );
    }
}

#[test]
fn a_last_imported_row_is_not_final_by_position() {
    let mut wire = recording("04-newest-page-without-opt-in");
    wire["result"]["messages"]
        .as_array_mut()
        .unwrap()
        .truncate(2);
    let unconfirmed = read(wire.clone());
    let unconfirmed = unconfirmed.of(&key()).unwrap();
    assert_eq!(unconfirmed.messages.len(), 2);
    assert_eq!(unconfirmed.turn_said("m2"), None);
    assert!(answers(unconfirmed, &[], false).is_empty());
    wire["result"]["turnSaid"] = json!({"m2":false});
    let confirmed = read(wire);
    let confirmed = confirmed.of(&key()).unwrap();
    assert_eq!(unconfirmed.messages, confirmed.messages);
    assert_eq!(answers(confirmed, &[], false), [EXPECTED[0]]);
}

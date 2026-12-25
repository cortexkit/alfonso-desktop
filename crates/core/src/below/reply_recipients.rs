//! A reply to another Alfonso's message that names no recipient. When the
//! chat no longer holds the arrival of the message it answers, the record
//! of its `peer_send` call says whom it went to. The record's shape is
//! Prefrontal's; every id is made up.

use std::{collections::HashMap, time::Instant};

use crate::{
    clock::Zone,
    panes::opens::Opens,
    wire::{
        ask_calls::{AskCalls, Standing},
        tool_display,
        transcript::{Key, Message, page},
        wake::{self, WakeItem, WakeRecord, WakeRefs},
    },
};
use serde_json::{Value, json};

use alfonso_chat::rows::items::{Arrival, Item, Party};
use alfonso_chat::rows::live::{
    Held, History, Identity, KeptPrefix, checked::items, take_stored_visits,
};

const MOTOR: &str = "agent_0123456789abcdef";
const WEST: &str = "agent_fedcba9876543210";
const SENT: &str = "pm_0123456789abcdef";
/// The message the reply answers.
const ANSWERED: &str = "pm_1111111111111111";
const WORDS: &str = "The hatch is closed.";

fn chat() -> Key {
    ("broca".into(), "alfonso:head".into())
}

/// The window's names for the Alfonsos it knows.
fn name_of(id: &str) -> Option<String> {
    match id {
        MOTOR => Some("Milo".into()),
        WEST => Some("WEST".into()),
        "agent_0000000000000042" => Some("SampleSender".into()),
        "agent_0000000000000043" => Some("SampleHeld".into()),
        _ => None,
    }
}

/// A `peer_send` call that went, with `input`, as a saved page holds it:
/// when it ended and how long its reply was, but not the reply itself.
fn send(input: Value) -> Value {
    json!({"type": "tool", "tool": "peer_send", "callKey": "ck_reply",
        "schemaPin": "tool:prefrontal:peer_send@1", "input": input,
        "outputBytes": 31, "startedAtMs": 2000, "finishedAtMs": 2281})
}

/// The same call with its reply, which names the message it sent as `id`.
fn send_with_reply(input: Value, id: &str) -> Value {
    let mut call = send(input);
    call["content"] = format!("queued pmid={id}").into();
    call["status"] = "completed".into();
    call
}

/// A reply to [`ANSWERED`] that names nobody.
fn reply() -> Value {
    send(json!({"reply_to_pmid": ANSWERED, "message": WORDS}))
}

/// The chat: the arrival that woke the Alfonso, when `woke`, then the
/// Alfonso's message holding `call`.
fn messages(woke: bool, call: Value) -> Vec<Message> {
    let mut rows = Vec::new();
    if woke {
        rows.push(
            json!({"messageId": "m1", "ordinal": 1, "role": "user", "createdAtMs": 1000,
            "notice": {"deliveredAs": "steer", "sender": "prefrontal"},
            "parts": [{"type": "text", "text": "Inbox: 1 notice"}]}),
        );
    }
    rows.push(
        json!({"messageId": "m2", "ordinal": 2, "role": "assistant", "createdAtMs": 2000,
        "parts": [call, {"type": "text", "text": "Answered."}]}),
    );
    let body = json!({"result": {"messages": rows}});
    page(&serde_json::to_vec(&body).unwrap()).unwrap().messages
}

/// What woke the Alfonso in `m1`: the message [`ANSWERED`], from `from`.
fn wakes(from: Option<wake::Party>) -> HashMap<String, Option<WakeRecord>> {
    let item = WakeItem {
        refs: WakeRefs::PeerMessage {
            id: ANSWERED.into(),
        },
        from,
        to: None,
        at: 1000,
        excerpt: "Is the hatch closed?".into(),
    };
    let record = WakeRecord {
        items: vec![item],
        omitted_items: None,
        notice_record: None,
    };
    HashMap::from([("m1".to_string(), Some(record))])
}

fn sender(agent: &str, name: Option<&str>) -> Option<wake::Party> {
    Some(wake::Party {
        agent_id: agent.into(),
        display_name: name.map(str::to_owned),
    })
}

/// Prefrontal's record of a reply that went to [`Milo`] as [`SENT`].
fn sent_record() -> Value {
    json!({"durationMs": 281, "messageId": SENT, "outcome": "success", "state": "sent", "toAgent": MOTOR})
}

/// The records read for `chat`'s reply call `ck_reply`, as the data layer
/// holds them once `record` has been read.
fn read_for(chat: &Key, record: Value) -> AskCalls {
    let mut calls = AskCalls::default();
    let now = Instant::now();
    let asked = calls
        .request_with_replies(chat, &[], &["ck_reply"], now)
        .unwrap();
    calls.begin(&asked);
    let body = json!({"result": {"calls": {"ck_reply": {"detail": false, "record": record}},
        "loadingWindowMs": 5000}});
    let records = tool_display::records(&serde_json::to_vec(&body).unwrap()).unwrap();
    calls.apply(&asked, Ok(records), now);
    calls
}

fn read(record: Value) -> AskCalls {
    read_for(&chat(), record)
}

#[test]
fn published_peer_records_confirm_only_registry_recipients() {
    for (name, expected) in [
        (
            "direct-send",
            Some(("agent_0000000000000041", "pm_0000000000000041")),
        ),
        (
            "reply-to-registry-sender",
            Some(("agent_0000000000000042", "pm_0000000000000042")),
        ),
        (
            "held-elsewhere",
            Some(("agent_0000000000000043", "pm_0000000000000043")),
        ),
        ("reply-to-outside-session", None),
        ("refused-unknown-recipient", None),
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/tool-views-peer-send-v1")
            .join(format!("{name}.json"));
        let sample: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let calls = read(sample["record"].clone());
        let recipient = calls.recipient(&chat(), "ck_reply", None);
        assert_eq!(
            recipient.map(|r| (r.agent.as_str(), r.message.as_deref().unwrap())),
            expected,
            "{name}"
        );
        if sample["input"].get("reply_to_pmid").is_some() {
            let sent = sent_card(
                &messages(false, send(sample["input"].clone())),
                &HashMap::new(),
                &calls,
            );
            assert_eq!(to(&sent).1, expected.map(|(agent, _)| agent), "{name}");
        }
    }
}

/// The message card the Alfonso's own send makes.
fn card(items: Vec<Item>) -> Arrival {
    items
        .into_iter()
        .find_map(|item| match item {
            Item::Message(sent) if matches!(&sent.from, Party::Alfonso { name, .. } if name == "Alma") => {
                Some(sent)
            }
            _ => None,
        })
        .expect("the send makes a message card")
}

/// The card for the send in `messages`, with what woke the Alfonso and the
/// records read.
fn sent_card(
    messages: &[Message],
    woke: &HashMap<String, Option<WakeRecord>>,
    calls: &AskCalls,
) -> Arrival {
    let (records, rode) = (HashMap::new(), HashMap::new());
    let key = chat();
    let held = Held {
        zone: Zone::Utc,
        now: 0,
        messages,
        wakes: woke,
        notice_records: &records,
        rode: &rode,
        writing: &[],
        standing: &|_, _| (Standing::Checking, None),
        recipient: &|call, sent| calls.recipient(&key, call, sent).cloned(),
        live: false,
    };
    card(items(&held, "Alma", &name_of))
}

fn to(card: &Arrival) -> (&str, Option<&str>) {
    match &card.to {
        Some(Party::Alfonso { name, id }) => (name.as_str(), id.as_deref()),
        other => panic!("not to a Fonso: {other:?}"),
    }
}

fn opens(to: &str, message: Option<&str>) -> Opens {
    Opens::Sent {
        to: to.into(),
        message: message.map(str::to_owned),
    }
}

/// The reply that once showed "Unknown" with no recipient's picture: the
/// chat no longer holds the arrival it answers, and the saved page holds
/// no reply to the call either. Its record names the Alfonso by id, so the
/// card names it and draws its creature, as a send that names that Alfonso
/// itself does, and opens their conversation at the message the record
/// names.
#[test]
fn a_reply_whose_answered_message_is_gone_names_the_recipient_its_record_gives() {
    let card = sent_card(
        &messages(false, reply()),
        &HashMap::new(),
        &read(sent_record()),
    );
    assert_eq!(to(&card), ("Milo", Some(MOTOR)));
    assert_eq!(card.reading.opens, opens("Milo", Some(SENT)));
    assert_eq!(card.text, WORDS);

    // A send that names the same Alfonso itself shows the same name.
    let named = send(json!({"agent_id": MOTOR, "message": WORDS}));
    let named = sent_card(
        &messages(false, named),
        &HashMap::new(),
        &AskCalls::default(),
    );
    assert_eq!(to(&named).0, "Milo");
    assert_eq!(named.reading.opens, opens("Milo", None));
}

/// Where the chat holds the call's reply too, it names the same message as
/// the record; a reply that names another message than the record does is
/// not the send the record is of.
#[test]
fn the_calls_reply_and_the_record_must_name_the_same_message() {
    let input = json!({"reply_to_pmid": ANSWERED, "message": WORDS});
    let agreeing = send_with_reply(input.clone(), SENT);
    let card = sent_card(
        &messages(false, agreeing),
        &HashMap::new(),
        &read(sent_record()),
    );
    assert_eq!(to(&card), ("Milo", Some(MOTOR)));
    assert_eq!(card.reading.opens, opens("Milo", Some(SENT)));

    let other = send_with_reply(input, "pm_9999999999999999");
    let card = sent_card(
        &messages(false, other),
        &HashMap::new(),
        &read(sent_record()),
    );
    assert_eq!(to(&card), ("Unknown", None));
    assert_eq!(
        card.reading.opens,
        opens("Unknown", Some("pm_9999999999999999"))
    );
}

/// Until a record confirms an Alfonso this window knows, the reply names
/// nobody: no record yet, a record refused or naming no Alfonso, an id the
/// window doesn't know, or a record of another chat's call.
#[test]
fn a_reply_names_nobody_until_a_record_confirms_a_known_alfonso() {
    let chat_messages = messages(false, reply());
    let unknown = |calls: &AskCalls| {
        let card = sent_card(&chat_messages, &HashMap::new(), calls);
        assert_eq!(to(&card), ("Unknown", None));
        assert_eq!(card.reading.opens, opens("Unknown", None));
    };
    unknown(&AskCalls::default());
    let mut refused = sent_record();
    refused["outcome"] = "error".into();
    unknown(&read(refused));
    let mut outside = sent_record();
    outside.as_object_mut().unwrap().remove("toAgent");
    unknown(&read(outside));
    let mut stranger = sent_record();
    stranger["toAgent"] = "agent_00000000000000ff".into();
    unknown(&read(stranger));
    unknown(&read_for(
        &("broca".into(), "another-chat".into()),
        sent_record(),
    ));

    // A message Prefrontal holds for later still has its recipient.
    let mut held = sent_record();
    held["state"] = "held".into();
    let card = sent_card(&chat_messages, &HashMap::new(), &read(held));
    assert_eq!(to(&card), ("Milo", Some(MOTOR)));
}

/// A refused send reached nobody: its card opens its own words, and no
/// record is taken for its recipient.
#[test]
fn a_refused_reply_opens_its_words() {
    let mut refused = reply();
    refused["isError"] = true.into();
    refused["status"] = "error".into();
    refused["content"] = "no message has that id".into();
    let card = sent_card(
        &messages(false, refused),
        &HashMap::new(),
        &read(sent_record()),
    );
    assert_eq!(to(&card), ("Unknown", None));
    assert_eq!(card.reading.opens, Opens::Words);
}

/// While the chat holds the arrival of the message a reply answers, with
/// its sender, that sender is whom the reply went to, by name and id, when
/// no record says otherwise. A record names the recipient over it, and an
/// arrival that names no sender says nothing of the reply's recipient.
#[test]
fn an_earlier_arrival_names_the_recipient_when_no_record_does() {
    let woke = messages(true, reply());
    let west = wakes(sender(WEST, Some("WEST")));
    let card = sent_card(&woke, &west, &AskCalls::default());
    assert_eq!(to(&card), ("WEST", Some(WEST)));
    assert_eq!(card.reading.opens, opens("WEST", None));
    // The record is the send's own account of where it went.
    let card = sent_card(&woke, &west, &read(sent_record()));
    assert_eq!(to(&card), ("Milo", Some(MOTOR)));
    // A record naming an Alfonso this window doesn't know leaves the arrival.
    let mut stranger = sent_record();
    stranger["toAgent"] = "agent_00000000000000ff".into();
    let card = sent_card(&woke, &west, &read(stranger));
    assert_eq!(to(&card), ("WEST", Some(WEST)));

    let nobody = wakes(None);
    let card = sent_card(&woke, &nobody, &read(sent_record()));
    assert_eq!(to(&card), ("Milo", Some(MOTOR)));
    let card = sent_card(&woke, &nobody, &AskCalls::default());
    assert_eq!(to(&card), ("Unknown", None));
}

/// A reply's words can quote or discuss another Alfonso, so a leading
/// "A → B:" never names its recipient; a message that answers nothing
/// still takes its recipient from there, as before.
#[test]
fn a_replys_words_never_name_its_recipient() {
    let words = format!("Alma \u{2192} WEST: {WORDS}");
    let arrow = send(json!({"reply_to_pmid": ANSWERED, "message": words}));
    let card = sent_card(
        &messages(false, arrow),
        &HashMap::new(),
        &AskCalls::default(),
    );
    assert_eq!(to(&card), ("Unknown", None));

    let plain = send(json!({"message": words}));
    let card = sent_card(
        &messages(false, plain),
        &HashMap::new(),
        &AskCalls::default(),
    );
    assert_eq!(to(&card), ("WEST", None));
}

/// A send that names its recipient, or goes outside the registry, says
/// where it went, whatever a record would say.
#[test]
fn a_named_or_outside_send_keeps_its_own_recipient() {
    let calls = read(sent_record());
    let named = send(json!({"agent": "WEST", "reply_to_pmid": ANSWERED, "message": WORDS}));
    let card = sent_card(&messages(false, named), &HashMap::new(), &calls);
    assert_eq!(to(&card), ("WEST", None));
    let outside = send(json!({"external": {"session_id": "ses_outside"},
        "reply_to_pmid": ANSWERED, "message": WORDS}));
    let card = sent_card(&messages(false, outside), &HashMap::new(), &calls);
    assert_eq!(to(&card), ("Another session", None));
}

/// A record read after the chat was made changes the reply's card, though
/// the part of the chat it stands in is kept between makings; with nothing
/// changed, that part is used again without reading its messages.
#[test]
fn a_late_record_remakes_the_kept_part_it_changes() {
    let stored = messages(false, reply());
    let key = chat();
    let history = History::of(key.clone(), &stored);
    let identity = Identity::alfonso("Alma");
    let (woke, records, rode) = (HashMap::new(), HashMap::new(), HashMap::new());
    let make = |calls: &AskCalls, kept: &mut Option<KeptPrefix>| {
        let held = Held {
            zone: Zone::Utc,
            now: 0,
            messages: &stored,
            wakes: &woke,
            notice_records: &records,
            rode: &rode,
            writing: &[],
            standing: &|_, _| (Standing::Checking, None),
            recipient: &|call, sent| calls.recipient(&key, call, sent).cloned(),
            live: false,
        };
        let projection = history.project(&held, &[], &identity, &name_of, &key, false);
        let cut = history.cut(&projection);
        assert_eq!(cut, stored.len(), "the reply stands in the kept part");
        card(projection.resume(kept, 0, cut, false, None).0)
    };
    let mut kept = None;
    let before = AskCalls::default();
    assert_eq!(to(&make(&before, &mut kept)), ("Unknown", None));
    take_stored_visits();
    assert_eq!(to(&make(&before, &mut kept)), ("Unknown", None));
    assert_eq!(take_stored_visits(), 0, "an unchanged chat was made again");

    let after = read(sent_record());
    let card = make(&after, &mut kept);
    assert_eq!(to(&card), ("Milo", Some(MOTOR)));
    assert_eq!(card.reading.opens, opens("Milo", Some(SENT)));
    assert!(take_stored_visits() > 0, "the kept part was not made again");
}

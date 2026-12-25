//! A message sent into a running Model Runner turn, whose stored copy the
//! chat shows from Chat Views' Simple history rather than from the live
//! window: the chat's window was read afresh from a point after it.

use super::*;
use crate::wire::transcript::{Before, Update, page};
use std::time::Instant;

/// One Model Runner chat, read whole and through the Simple view.
const FULL: &[u8] = fixture_bytes!("phone-reader-reply-method-v5/01-newest-page.json");
const SIMPLE: &[u8] = fixture_bytes!("phone-reader-reply-method-v5/05-simple-page.json");
/// Occipital's answer to a message sent with `mode: "steer"`.
const STEER_RECEIPT: &[u8] = fixture_bytes!("phone-reader-send-modes-v1/01-steer.json");
const STEER_ID: &str = "5f1d2c3a-7b8e-4c9d-a0e1-2f3a4b5c6d01";

fn key() -> Key {
    ("broca".into(), "alfonso:head".into())
}

fn full_rows() -> Vec<Message> {
    page(FULL).unwrap().messages
}

/// Rows wait for their wake records; this chat has none.
fn release_wakes(all: &mut Transcripts) {
    while let Some(wakes) = all.begin_wakes(&key(), Instant::now()) {
        all.apply_wakes(&key(), &wakes, Ok(Default::default()), Instant::now());
    }
}

/// The chat as it stood while the turn of `m4` to `m6` ran: everything up to
/// `m6` held.
fn while_the_turn_ran() -> Transcripts {
    let mut all = Transcripts::default();
    all.apply_test(&key(), Update::Readable(Readable::Ready));
    let rows: Vec<Message> = full_rows()
        .into_iter()
        .take_while(|row| row.ordinal.is_some_and(|ordinal| ordinal <= 6))
        .collect();
    assert_eq!(rows.last().unwrap().message_id, "m6");
    all.apply_test(&key(), Update::Replaced(rows, Some(Before::Ordinal(1))));
    release_wakes(&mut all);
    all
}

/// `text` sent then as a steer, which Occipital took into the turn.
fn steered(all: &Transcripts, text: &str) -> Sent {
    let mut sent = new_sent("alf", &key(), text.into(), Vec::new(), 6_500, true, all);
    sent.id = STEER_ID.into();
    // The recording's chat reads as idle, so mark the send as made into the
    // running turn, as a send made while it ran is.
    sent.steer = true;
    sent.into_turn = true;
    sent.state = SendState::Sending;
    let delivery = sent.recorded_delivery(Ok(STEER_RECEIPT.to_vec()));
    let mut outbox = Outbox::default();
    outbox.sent.push(sent);
    outbox.apply_delivery(STEER_ID, delivery);
    let sent = outbox.get(STEER_ID).unwrap();
    assert_eq!(sent.state, SendState::Taken, "Occipital took the steer");
    sent
}

/// The same chat later, read afresh from `m8` on, with the Simple history
/// before it read from its newest end, as the Conversation level reads it:
/// the person's `m7` stands in the Simple history alone.
fn read_afresh_from_m8(all: &mut Transcripts) {
    let window: Vec<Message> = full_rows()
        .into_iter()
        .skip_while(|row| row.ordinal.is_some_and(|ordinal| ordinal < 8))
        .collect();
    assert_eq!(window[0].message_id, "m8");
    all.apply_test(&key(), Update::Replaced(window, Some(Before::Ordinal(8))));
    release_wakes(all);
    let asked = all
        .simple_newest_request(&key())
        .expect("the Simple history reads from its newest end");
    all.begin_simple(&key());
    all.apply_simple(&key(), &asked, page(SIMPLE));
    release_wakes(all);
    let held = all.of(&key()).unwrap();
    assert!(held.messages.iter().all(|row| row.message_id != "m7"));
    assert!(
        held.simple
            .messages
            .iter()
            .any(|row| row.message_id == "m7"),
        "the chat shows m7 from its Simple history"
    );
}

#[test]
fn a_steer_the_chat_shows_from_its_simple_history_leaves_the_foot_of_the_chat() {
    let mut all = while_the_turn_ran();
    let sent = steered(&all, "What changed?");
    let mut outbox = Outbox::default();
    outbox.sent.push(sent);
    assert!(outbox.arrived(&all).is_empty(), "not stored yet");

    read_afresh_from_m8(&mut all);
    assert_eq!(
        outbox.arrived(&all),
        [STEER_ID],
        "the stored steer retires the copy at the foot of the chat"
    );
    assert_eq!(
        outbox.sent[0]
            .arrived_message(&all)
            .map(|row| row.message_id.as_str()),
        Some("m7"),
        "the send's pictures settle on the stored row"
    );
}

/// The same words stored before the send are another message: the copy
/// keeps waiting for its own.
#[test]
fn an_older_message_with_the_same_words_in_the_simple_history_is_not_the_steer() {
    let mut all = while_the_turn_ran();
    let sent = steered(&all, "Did the build pass?");
    let mut outbox = Outbox::default();
    outbox.sent.push(sent);

    read_afresh_from_m8(&mut all);
    let held = all.of(&key()).unwrap();
    assert!(
        held.simple
            .messages
            .iter()
            .any(|row| row.message_id == "m3" && text_of(row) == "Did the build pass?"),
        "the Simple history holds the earlier message with these words"
    );
    assert!(outbox.arrived(&all).is_empty());
    assert!(outbox.sent[0].arrived_message(&all).is_none());
}

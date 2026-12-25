//! A message the person steered into a running Model Runner turn, and one they
//! queued behind it, as Chat Views served them once Model Runner stored them
//! (Model Runner's own recording on a head that Agent Coordination runs,
//! replayed through Chat Views' handlers). The copy of each at the foot of the
//! chat must be found stored by the id it was sent with, wherever the chat
//! holds the stored row: the steer is stored in the middle of the turn, not at
//! the end of the chat, so it can stand in the Simple history before the live
//! window rather than in the window.

use super::*;
use crate::wire::transcript::{Before, Marks, SentBy, Update, page};
use std::time::Instant;

/// The newest page, full view: Agent Coordination's system text and first
/// message, the held tool call and its result, the steer at ordinal 5, the
/// answer to it, the queued message at ordinal 7 and the answer to that.
const FULL: &[u8] = fixture_bytes!("phone-reader-steer-stored-v1/01-page.json");
/// The same read through the Simple view: the person's two messages and the
/// two answers, ordinals 5 to 8. Agent Coordination's rows are left out.
const SIMPLE: &[u8] = fixture_bytes!("phone-reader-steer-stored-v1/02-page-simple.json");

const STEER_ID: &str = "client-steer-1";
const STEER_TEXT: &str = "synthetic steer correction";
const QUEUE_ID: &str = "client-queue-1";
const QUEUE_TEXT: &str = "synthetic queued follow-up";
/// When the person sent both, on the recording's clock: after the held call
/// was written (ordinal 3, at ...554) and before the runner stored the steer
/// (at ...560). Using the recording's own time keeps the rule that counts a
/// taken send as stored once everything held is much newer than it (the age
/// rule in `arrived`) from deciding any of these tests.
const SENT_AT: i64 = 1_797_711_589_557;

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

/// A chat whose live window holds `rows`, with older history from `before`.
fn holding(rows: Vec<Message>, before: Option<Before>) -> Transcripts {
    let mut all = Transcripts::default();
    all.apply_test(&key(), Update::Readable(Readable::Ready));
    all.apply_test(&key(), Update::Replaced(rows, before));
    release_wakes(&mut all);
    all
}

/// The whole recorded page held in the window.
fn holding_the_whole_page() -> Transcripts {
    let full = page(FULL).unwrap();
    holding(full.messages, full.before)
}

/// The chat as it stood while the first turn ran, its held call's result
/// stored: everything up to ordinal 4 held.
fn while_the_turn_ran() -> Transcripts {
    let rows: Vec<Message> = full_rows()
        .into_iter()
        .take_while(|row| row.ordinal.is_some_and(|ordinal| ordinal <= 4))
        .collect();
    assert_eq!(rows.last().and_then(|row| row.ordinal), Some(4));
    holding(rows, None)
}

/// `text` sent under `id` while the first turn ran: into that turn as a steer,
/// or behind it as a queued message. Its runner took it.
fn sent_then(all: &Transcripts, id: &str, text: &str, steer: bool) -> Sent {
    let mut sent = new_sent("alf", &key(), text.into(), Vec::new(), SENT_AT, steer, all);
    assert_eq!(sent.after, Some(4), "sent after the held call's result");
    sent.id = id.into();
    // Whether the chat takes a steer and has a turn running comes from reads
    // the recording doesn't carry, so the send is marked as the app makes one
    // into a running turn. The recording has no send receipt either: the send
    // stands as one its runner took.
    sent.steer = steer;
    sent.into_turn = steer;
    sent.state = SendState::Taken;
    sent
}

fn outbox_of(sent: impl IntoIterator<Item = Sent>) -> Outbox {
    let mut outbox = Outbox::default();
    outbox.sent.extend(sent);
    outbox
}

/// The same chat later, read afresh from the answer to the steer (ordinal 6)
/// on, with the Simple history before that read from its newest end, as the
/// Conversation level reads it: the steer stands in the Simple history alone.
fn read_afresh_after_the_steer() -> Transcripts {
    let window: Vec<Message> = full_rows()
        .into_iter()
        .skip_while(|row| row.ordinal.is_some_and(|ordinal| ordinal <= 5))
        .collect();
    assert_eq!(window[0].ordinal, Some(6));
    let mut all = holding(window, Some(Before::Ordinal(6)));
    let asked = all
        .simple_newest_request(&key())
        .expect("the Simple history reads from its newest end");
    all.begin_simple(&key());
    all.apply_simple(&key(), &asked, page(SIMPLE));
    release_wakes(&mut all);
    let held = all.of(&key()).unwrap();
    assert!(
        held.messages
            .iter()
            .all(|row| row.client_message_id.as_deref() != Some(STEER_ID)),
        "the live window doesn't hold the steer"
    );
    assert!(
        held.simple
            .messages
            .iter()
            .any(|row| row.ordinal == Some(5)
                && row.client_message_id.as_deref() == Some(STEER_ID)),
        "the Simple history holds the steer at ordinal 5"
    );
    all
}

/// What the README says of both pages, as this app decodes them: the person's
/// two rows keep their ordinals and ids in both views and carry no mark of
/// another sender, so each is the person's own. Agent Coordination's system
/// text and first message, in the full view alone, are marked as its own.
#[test]
fn the_recorded_pages_hold_the_persons_rows_with_their_ids() {
    let own = Marks::default();
    let agent_coordination = Marks {
        sent_by: Some(SentBy {
            module: "prefrontal".into(),
        }),
        ..Marks::default()
    };
    let steer = (Some(5), Some(STEER_ID), STEER_TEXT.to_string(), &own);
    let queue = (Some(7), Some(QUEUE_ID), QUEUE_TEXT.to_string(), &own);
    let first = (
        Some(2),
        None,
        "synthetic initial task".to_string(),
        &agent_coordination,
    );
    for (name, body, ordinals, users) in [
        (
            "01-page",
            FULL,
            &[1, 2, 3, 4, 5, 6, 7, 8][..],
            vec![first, steer.clone(), queue.clone()],
        ),
        (
            "02-page-simple",
            SIMPLE,
            &[5, 6, 7, 8][..],
            vec![steer, queue],
        ),
    ] {
        let page = page(body).unwrap();
        assert!(page.unreadable.is_empty(), "{name}: {:?}", page.unreadable);
        assert_eq!(page.before, None, "{name} reaches the chat's start");
        let held: Vec<_> = page.messages.iter().filter_map(|row| row.ordinal).collect();
        assert_eq!(held, ordinals, "{name}");
        let persons: Vec<_> = page
            .messages
            .iter()
            .filter(|row| row.role == Role::User)
            .map(|row| {
                (
                    row.ordinal,
                    row.client_message_id.as_deref(),
                    text_of(row),
                    &row.marks,
                )
            })
            .collect();
        assert_eq!(persons, users, "{name}");
    }
    // In the full view Agent Coordination starts the turn, and the steer
    // stands between the held call's result and the answer to it.
    let rows: Vec<_> = full_rows()
        .into_iter()
        .map(|row| (row.ordinal, row.role, row.marks))
        .collect();
    assert_eq!(
        rows,
        [
            (
                Some(1),
                Role::Other("system".into()),
                agent_coordination.clone()
            ),
            (Some(2), Role::User, agent_coordination.clone()),
            (Some(3), Role::Assistant, own.clone()),
            (Some(4), Role::Tool, own.clone()),
            (Some(5), Role::User, own.clone()),
            (Some(6), Role::Assistant, own.clone()),
            (Some(7), Role::User, own.clone()),
            (Some(8), Role::Assistant, own.clone()),
        ]
    );
}

#[test]
fn a_stored_steer_and_queued_message_are_found_by_their_ids() {
    let all = while_the_turn_ran();
    let outbox = outbox_of([
        sent_then(&all, STEER_ID, STEER_TEXT, true),
        sent_then(&all, QUEUE_ID, QUEUE_TEXT, false),
    ]);
    assert!(outbox.arrived(&all).is_empty(), "neither stored yet");

    let all = holding_the_whole_page();
    assert_eq!(
        outbox.arrived(&all),
        [STEER_ID, QUEUE_ID],
        "both stored rows retire the copies at the foot of the chat"
    );
    for (sent, ordinal) in outbox.sent.iter().zip([5, 7]) {
        let row = sent
            .arrived_message(&all)
            .unwrap_or_else(|| panic!("{} settles on its stored row", sent.id));
        assert_eq!(
            (row.ordinal, row.client_message_id.as_deref()),
            (Some(ordinal), Some(sent.id.as_str())),
            "{} is the row stored with its id",
            sent.id
        );
    }
}

/// The window was read afresh from after the steer, so its stored row is in
/// the Simple history alone, and the copy must still leave the foot of the
/// chat.
#[test]
fn a_steer_stored_before_the_window_is_found_by_its_id_in_the_simple_history() {
    let all = while_the_turn_ran();
    let outbox = outbox_of([sent_then(&all, STEER_ID, STEER_TEXT, true)]);

    let all = read_afresh_after_the_steer();
    assert_eq!(
        outbox.arrived(&all),
        [STEER_ID],
        "the steer stored in the Simple history retires the copy at the foot of the chat"
    );
    let row = outbox.sent[0]
        .arrived_message(&all)
        .expect("the steer settles on its stored row");
    assert_eq!(
        (row.ordinal, row.client_message_id.as_deref()),
        (Some(5), Some(STEER_ID))
    );
}

/// A row stored with an id is only ever the send made with that id: the same
/// words sent under another id keep waiting for their own row, wherever the
/// steer's row is held.
#[test]
fn a_send_with_another_id_and_the_same_words_is_not_the_stored_steer() {
    let all = while_the_turn_ran();
    let outbox = outbox_of([sent_then(&all, "client-steer-2", STEER_TEXT, true)]);

    for (held, all) in [
        ("the whole page", holding_the_whole_page()),
        ("the Simple history", read_afresh_after_the_steer()),
    ] {
        assert!(outbox.arrived(&all).is_empty(), "{held}");
        assert!(outbox.sent[0].arrived_message(&all).is_none(), "{held}");
    }
}

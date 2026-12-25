use super::*;
use crate::wire::outbox::{Choice, Upload, standing};
use crate::{attachments::Staged, clock::Zone, wire::SnapshotEvent};
use std::sync::Arc;
use subc_client_rs::CallError;

const MOVING: &[u8] = fixture_bytes!("phone-reader-send-moved-v1/01-send-moving.json");
const MOVED: &[u8] = fixture_bytes!("phone-reader-send-moved-v1/02-send-moved-here.json");
const ARCHIVED: &[u8] = fixture_bytes!("phone-reader-archived-v1/03-send-archived.json");
/// A runner refusing the send while its harness switches, before and after
/// the new host started, and once the chat has left the session. Occipital
/// passes all three on as its own `session_moving`.
const RUNNER_MOVING: [&[u8]; 3] = [
    fixture_bytes!("phone-reader-send-runner-moving-v2/01-send-runner-moving.json"),
    fixture_bytes!("phone-reader-send-runner-moving-v2/02-send-runner-moving-host-started.json"),
    fixture_bytes!("phone-reader-send-runner-moving-v2/03-send-session-left.json"),
];

fn local(harness: &str, session: &str) -> MoveReaders {
    let key = (harness.into(), session.into());
    MoveReaders {
        residence: Some(residence::Session {
            harness: harness.into(),
            state: "active".into(),
            session: Some(session.into()),
        }),
        destination: MoveDestination::Local {
            key,
            runner: Some("broca".into()),
            ready: true,
        },
        ..MoveReaders::default()
    }
}

fn queue(outbox: &mut Outbox, id: &str, text: &str) {
    let mut sent = Sent::for_test(text, SendState::Sending);
    sent.id = id.into();
    outbox.enqueue(sent);
    outbox.ready(id);
}

fn step(outbox: &mut Outbox, now: f64, readers: &MoveReaders) -> Advance {
    outbox.advance("a", now, readers.clone(), &Transcripts::default())
}

fn reply(outbox: &mut Outbox, id: &str, fixture: Option<&[u8]>) {
    let result = match fixture {
        Some(body) => Err(CallError::Module(serde_json::from_slice(body).unwrap())),
        None => Ok(br#"{"result":{"ok":true}}"#.to_vec()),
    };
    let sent = outbox.get(id).expect("message is kept");
    outbox.apply_delivery(id, sent.recorded_delivery(result));
}

fn waiting(readers: &MoveReaders) -> Outbox {
    let mut outbox = Outbox::default();
    queue(&mut outbox, "first", "keep this");
    assert_eq!(
        step(&mut outbox, 0., readers).send.as_deref(),
        Some("first")
    );
    reply(&mut outbox, "first", Some(MOVING));
    outbox
}

#[test]
fn moving_send_shows_the_move_and_offers_edit_and_delete() {
    let outbox = waiting(&local("opencode", "ses_a"));
    let seen = standing(
        &outbox.sent[0],
        None,
        || Some("Lark"),
        || None,
        |_| String::new(),
        (0, || 0),
        Zone::Local,
    );
    assert_eq!(
        seen.line,
        "Lark is moving. Your message goes out once the move is done."
    );
    assert_eq!(
        seen.choices().collect::<Vec<_>>(),
        [Choice::Edit, Choice::Delete]
    );
}

/// A harness switch holds a send exactly as a move does: the same waiting
/// state and the same line, whatever words the runner put in its message.
#[test]
fn a_runner_refusing_during_a_harness_switch_waits_like_a_move() {
    let readers = local("opencode", "ses_a");
    let moved = waiting(&readers);
    for body in RUNNER_MOVING {
        let mut outbox = Outbox::default();
        queue(&mut outbox, "first", "keep this");
        assert_eq!(
            step(&mut outbox, 0., &readers).send.as_deref(),
            Some("first")
        );
        reply(&mut outbox, "first", Some(body));
        assert_eq!(outbox.sent[0].state, moved.sent[0].state);
        let seen = standing(
            &outbox.sent[0],
            None,
            || Some("Lark"),
            || None,
            |_| String::new(),
            (0, || 0),
            Zone::Local,
        );
        assert_eq!(
            seen.line,
            "Lark is moving. Your message goes out once the move is done."
        );
    }
}

#[test]
fn moving_send_retries_every_five_seconds_and_rollback_preserves_id_and_uploads() {
    let readers = local("opencode", "ses_a");
    let mut outbox = waiting(&readers);
    outbox.sent[0].files.push(Staged {
        name: "notes.txt".into(),
        mime: "text/plain".into(),
        bytes: Arc::from(&b"notes"[..]),
    });
    outbox.sent[0].uploads = vec![Upload::Done("/project/notes.txt".into())];
    assert_eq!(step(&mut outbox, 1., &readers).wake, Some(6.));
    assert!(step(&mut outbox, 5.999, &readers).send.is_none());
    assert_eq!(
        step(&mut outbox, 6., &readers).send.as_deref(),
        Some("first")
    );
    reply(&mut outbox, "first", Some(MOVING));
    assert_eq!(step(&mut outbox, 6., &readers).wake, Some(11.));
    assert_eq!(
        step(&mut outbox, 11., &readers).send.as_deref(),
        Some("first")
    );
    let sent = &outbox.sent[0];
    assert_eq!(sent.session, "ses_a", "a rollback uses the original chat");
    assert_eq!(sent.uploads, [Upload::Done("/project/notes.txt".into())]);
    reply(&mut outbox, "first", None);
    assert_eq!(outbox.sent[0].state, SendState::Taken);
    assert!(step(&mut outbox, 100., &readers).send.is_none());
}

/// While Prefrontal's fleet row lists an open harness move, the old chat
/// refuses every send, so a waiting message isn't tried again on a timer.
/// When the move ends it goes to the chat the row names: the new one after
/// the move arrived, the old one after a stop.
#[test]
fn a_message_waits_for_an_open_harness_move_then_follows_the_fleet_row() {
    let old = local("opencode2", "ses_old");
    let switching = MoveReaders {
        switching: true,
        ..old.clone()
    };
    for (after, session) in [
        (local("claude-code", "ses_new"), "ses_new"),
        (old, "ses_old"),
    ] {
        let mut outbox = waiting(&switching);
        for now in [1., 6., 60., 3600.] {
            let next = step(&mut outbox, now, &switching);
            assert!(next.send.is_none(), "no try while the move is open");
            assert_eq!(next.wake, None, "no timer while the move is open");
        }
        assert_eq!(
            step(&mut outbox, 3601., &after).send.as_deref(),
            Some("first"),
            "the move's end sends the message at once"
        );
        assert_eq!(outbox.sent[0].session, session);
    }
}

#[test]
fn moving_sends_follow_the_new_chat_in_press_order() {
    let before = local("opencode", "ses_a");
    let after = local("broca", "ses_b");
    let mut outbox = Outbox::default();
    queue(&mut outbox, "first", "before the refusal");
    assert_eq!(
        step(&mut outbox, 0., &before).send.as_deref(),
        Some("first")
    );
    queue(&mut outbox, "second", "while the first was on the wire");
    assert_eq!(
        step(&mut outbox, 0., &before).send.as_deref(),
        Some("second")
    );
    // Both were already on the wire when the first move refusal arrived.
    // The later message's answer cannot make it pass the earlier message.
    reply(&mut outbox, "second", Some(MOVING));
    queue(&mut outbox, "third", "after the refusal");
    assert!(step(&mut outbox, 0.1, &after).send.is_none());
    reply(&mut outbox, "first", Some(MOVING));
    assert_eq!(step(&mut outbox, 0.25, &before).wake, Some(5.25));
    assert!(outbox.sent[1].waits_on_move());
    assert!(outbox.sent[2].waits_on_move());
    for (index, id) in ["first", "second", "third"].into_iter().enumerate() {
        assert_eq!(step(&mut outbox, 1., &after).send.as_deref(), Some(id));
        assert_eq!(
            (&*outbox.sent[index].harness, &*outbox.sent[index].session),
            ("broca", "ses_b")
        );
        assert!(step(&mut outbox, 1., &after).send.is_none());
        reply(&mut outbox, id, None);
    }
}

#[test]
fn a_plain_moving_state_does_not_authorize_an_automatic_send() {
    let readers = local("opencode", "ses_a");
    let mut outbox = Outbox::default();
    queue(&mut outbox, "first", "keep this");
    assert_eq!(
        step(&mut outbox, 0., &readers).send.as_deref(),
        Some("first")
    );
    outbox.set_state("first", SendState::Moving);
    assert!(!outbox.has_move_queue("a"));
    assert!(step(&mut outbox, 10., &readers).send.is_none());
}

#[test]
fn moving_send_tries_immediately_when_the_sessions_row_changes() {
    let before = local("opencode", "ses_a");
    let mut outbox = waiting(&before);
    assert_eq!(step(&mut outbox, 4., &before).wake, Some(9.));
    let mut sessions = sessions::Sessions::default();
    let notice = sessions::notice(br#"{"kind":"resync","sessions":[{"harness":"opencode","session":"ses_a","runner":"thalamus-harness"}]}"#).unwrap();
    sessions
        .agent("a")
        .apply(SnapshotEvent::Notice(notice.0, notice.1));
    let observed = MoveReaders {
        sessions: sessions.observed("a"),
        ..before
    };
    assert_eq!(
        step(&mut outbox, 4.1, &observed).send.as_deref(),
        Some("first")
    );
}

#[test]
fn moving_send_archived_reply_stops_the_whole_waiting_queue() {
    let readers = local("opencode", "ses_a");
    let mut outbox = waiting(&readers);
    queue(&mut outbox, "second", "keep this too");
    step(&mut outbox, 0., &readers);
    assert_eq!(
        step(&mut outbox, 5., &readers).send.as_deref(),
        Some("first")
    );
    reply(&mut outbox, "first", Some(ARCHIVED));
    assert_eq!(
        outbox.sent[0].state,
        SendState::Archived,
        "an archived refusal must end the wait"
    );
    assert_eq!(outbox.sent[1].state, SendState::Archived);
    assert!(step(&mut outbox, 10., &readers).send.is_none());
}

#[test]
fn moving_send_refreshes_a_named_holder_and_does_not_send_to_the_refused_chat() {
    let before = local("opencode", "ses_a");
    let after = local("broca", "ses_b");
    for (readers, expected) in [(&before, None), (&after, Some("first"))] {
        let mut outbox = waiting(&before);
        step(&mut outbox, 0., &before);
        assert_eq!(
            step(&mut outbox, 5., &before).send.as_deref(),
            Some("first")
        );
        reply(&mut outbox, "first", Some(MOVED));
        let next = step(&mut outbox, 5., readers);
        assert!(next.refresh_holder);
        assert_eq!(next.send.as_deref(), expected);
        if expected.is_none() {
            assert_eq!(outbox.sent[0].state, SendState::Elsewhere);
        }
    }
}

#[test]
fn moving_send_leaves_the_queue_when_its_reader_knows_it_is_elsewhere() {
    let before = local("opencode", "ses_a");
    let mut outbox = waiting(&before);
    let away = MoveReaders {
        destination: MoveDestination::Elsewhere,
        ..before
    };
    assert!(step(&mut outbox, 0., &away).send.is_none());
    assert_eq!(outbox.sent[0].state, SendState::Elsewhere);
}

#[test]
fn moving_send_restart_preserves_words_order_ids_and_files() {
    let readers = local("opencode", "ses_a");
    let mut outbox = waiting(&readers);
    let file = Staged {
        name: "notes.txt".into(),
        mime: "text/plain".into(),
        bytes: Arc::from(&b"notes"[..]),
    };
    outbox.sent[0].files.push(file.clone());
    outbox.sent[0]
        .uploads
        .push(Upload::Done("notes.txt".into()));
    queue(&mut outbox, "second", "queued words");
    let path = std::env::temp_dir().join(format!("moving-sends-{}.json", super::super::new_id()));
    MovingSends::from_outbox(&outbox).write(&path).unwrap();
    let mut restored = Outbox::default();
    MovingSends::read(&path).unwrap().restore(&mut restored);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(restored.sent[0].files, [file]);
    assert_eq!(restored.sent[0].uploads, [Upload::Done("notes.txt".into())]);
    assert_eq!(restored.sent[1].text, "queued words");
    assert_eq!(
        step(&mut restored, 0., &readers).send.as_deref(),
        Some("first")
    );
    reply(&mut restored, "first", None);
    assert_eq!(
        step(&mut restored, 0., &readers).send.as_deref(),
        Some("second")
    );
}

#[test]
fn moving_send_does_not_include_a_runners_uncontracted_refusal() {
    let refusal = br#"{"code":"runner_refused","message":"refused","detail":{"runnerCode":"session_moving"}}"#;
    let mut outbox = Outbox::default();
    queue(&mut outbox, "first", "keep this");
    reply(&mut outbox, "first", Some(refusal));
    assert!(matches!(outbox.sent[0].state, SendState::HostRefused(_)));
    assert!(!outbox.has_move_queue("a"));
}

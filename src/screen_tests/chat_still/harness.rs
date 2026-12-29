//! A Fonso gets another harness, and with it a new session with the same chat. A
//! message that was never delivered stays in the chat, and the new session is the
//! one it belongs to from then on.

use alfonso_chat::list::shared::Answer;
use alfonso_core::panes::chat_files::{
    send_in_place_operation, send_operation, take_back_operation,
};
use alfonso_core::wire::outbox::{self, CHAT_CHANGED_SINCE, SendState, Upload};
use alfonso_core::wire::transcript::Key;

use super::listed::{Played, Plays, recorded};
use super::*;
use crate::chat::served;

const ID: &str = "desktop-never-delivered";
const WORDS: &str = "Please look at the plan once more";
const PLAN: &str = "STRUCTURE.md";

/// The person's message, which its host gave up on.
fn refused(rev: u64) -> Value {
    json!({
        "id": ID, "rev": rev, "kind": "person", "state": "refused", "simple": true,
        "place": "~001797940800000", "atMs": 1_797_940_800_000_i64,
        "content": {"text": WORDS, "reason": "runner_unavailable",
            "parts": [{"type": "text", "text": WORDS, "partIndex": 0}]},
    })
}

/// The notice after `opened` that has the refused message.
fn news(opened: &Answer) -> Answer {
    let (after, as_of) = (opened.as_of, opened.as_of + 1);
    serde_json::from_value(json!({
        "log": opened.log, "after": after, "asOf": as_of, "view": "full",
        "entries": [refused(as_of)],
    }))
    .unwrap()
}

fn new_chat() -> Key {
    ("pi".into(), "after-the-change".into())
}

/// The chat before the change, at whose end stands the refused message. With `own`
/// this app sent it, with a file whose upload to the old session was done.
fn with_refused(level: Level, own: bool) -> (Played, Answer) {
    let (opened, _) = recorded("anthropic");
    let mut played = Played::new(&opened, level);
    let (agent, chat) = (played.agent.clone(), played.chat.clone());
    played.rt.update(|s, _| {
        s.chat_sends = Some(Vec::new());
        if !own {
            return;
        }
        let plan = concat!(env!("CARGO_MANIFEST_DIR"), "/STRUCTURE.md");
        let plan = alfonso_core::attachments::Staged {
            name: PLAN.into(),
            mime: "text/markdown".into(),
            bytes: std::fs::read(plan).unwrap().into(),
        };
        let now = s.model.now;
        let sent = outbox::new_sent(&agent, &chat, WORDS.into(), vec![plan], now, false, None);
        let mut sent = sent.with_uploads_for_test(vec![Upload::Done("/old/plan".into())]);
        (sent.id, sent.state) = (ID.into(), SendState::Taken);
        s.data.outbox.sent.push(sent);
    });
    played.hears(&news(&opened));
    settle(&mut played.rt, 4);
    // A window that has just come up takes no press yet.
    played.rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
    (played, opened)
}

/// The Fonso has its new session from here on, whose list is `told`.
fn changes_harness(played: &mut Played, told: &Answer) {
    let (agent, chat) = (played.agent.clone(), new_chat());
    played.chat = chat.clone();
    played.rt.update(|s, _| {
        served::lives_in(s, &agent, &chat);
        s.data.hold_chat_as(&chat, told, 0);
    });
    settle(&mut played.rt, 6);
}

fn times(rt: &Runtime<App>, words: &str) -> usize {
    let elements = rt.elements().into_iter();
    let texts = elements.filter(|e| !e.exiting).filter_map(|e| e.text);
    texts.filter(|text| text.contains(words)).count()
}

/// Presses the choice `does` under the message, once the rows have come to rest.
#[track_caller]
fn presses(played: &mut Played, does: &str) {
    played.rests();
    let button = rect_of(&played.rt, &format!("sent-{does}-{ID}"));
    click(
        &mut played.rt,
        button.unwrap_or_else(|| panic!("{does} is offered")),
    );
    settle(&mut played.rt, 2);
}

/// The message stands once, says why it wasn't sent, and nothing went.
#[track_caller]
fn stands_in_the_new_chat(played: &Played) {
    let rt = &played.rt;
    assert_eq!(times(rt, WORDS), 1, "it stands once");
    assert_eq!(times(rt, CHAT_CHANGED_SINCE), 0);
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
    let sent = rt.state.data.outbox.get(ID).expect("this app keeps it");
    assert_eq!((sent.harness, sent.session), new_chat());
}

/// The recorded chat with the refused message, as the new session's list has it.
fn with_the_message(opened: &Answer) -> Answer {
    let mut told = opened.clone();
    let row = refused(told.as_of);
    told.entries.push(serde_json::from_value(row).unwrap());
    told
}

#[test]
fn a_refused_message_goes_along_and_is_sent_again_or_deleted_there() {
    let new = new_chat();
    for level in Level::ALL {
        for again in [true, false] {
            let (mut played, opened) = with_refused(level, true);
            changes_harness(&mut played, &with_the_message(&opened));
            stands_in_the_new_chat(&played);
            crate::gate::take_authorized();
            let own = played.rt.state.data.outbox.get(ID).unwrap();
            let does = if again { "retry" } else { "delete" };
            presses(&mut played, does);

            let state = &played.rt.state;
            let went = state.chat_sends.as_ref().unwrap();
            let expected = if again {
                assert_eq!(went.len(), 1, "it went once");
                assert_ne!(went[0].id, ID, "as a new message");
                assert_eq!((&went[0].harness, &went[0].session), (&new.0, &new.1));
                assert_eq!(went[0].files, own.files);
                assert_eq!(went[0].uploads_for_test(), [Upload::NotDone]);
                let send = send_operation(&new.1, WORDS, &own.files);
                send_in_place_operation(send, ID)
            } else {
                assert!(went.is_empty() && state.data.outbox.sent.is_empty());
                take_back_operation(&new.1, ID)
            };
            assert_eq!(state.chat_send_operations, std::slice::from_ref(&expected));
            assert_eq!(crate::gate::take_authorized(), [expected]);
        }
    }
}

#[test]
fn a_refused_message_that_the_new_list_has_a_second_later_goes_along_too() {
    let (mut played, opened) = with_refused(Level::Work, true);
    changes_harness(&mut played, &opened);
    for _ in 0..60 {
        tick(&mut played.rt);
    }
    let session = |played: &Played| played.rt.state.data.outbox.get(ID).unwrap().session;
    assert_eq!(
        session(&played),
        "played",
        "nobody says yet that it is there"
    );
    assert_eq!(times(&played.rt, WORDS), 1);

    played.hears(&news(&opened));
    settle(&mut played.rt, 6);
    stands_in_the_new_chat(&played);
}

fn remote_message(level: Level, content: Value) -> Played {
    let (opened, _) = recorded("anthropic");
    let mut played = Played::new(&opened, level);
    let mut update = news(&opened);
    update.entries[0].content = content.as_object().unwrap().clone();
    played.rt.update(|s, _| s.chat_sends = Some(Vec::new()));
    played.hears(&update);
    played.rests();
    played.rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
    played
}

fn refused_photo() -> Value {
    json!({
        "state": "unsent", "reason": "error", "runnerCode": "account_limit_exhausted",
        "text": WORDS, "parts": [{"type": "file", "filename": "pixel.jpg", "mime": "image/jpeg",
            "attachment_id": "00000000000000000000000000000001", "byteCount": 629,
            "sha256": "6ed4511bd5ede484a9bc65addb98f9c276c3950310642e6237358ee96c328a50"}]
    })
}

#[test]
fn a_refused_phone_picture_never_offers_to_send_or_edit_only_its_caption() {
    for level in Level::ALL {
        let mut played = remote_message(level, refused_photo());
        let rt = &played.rt;
        assert_eq!(times(rt, WORDS), 1);
        // The shared chat rules still offer both. Neither may send or take
        // back anything, and each says why.
        for action in ["retry", "edit"] {
            if rect_of(&played.rt, &format!("sent-{action}-{ID}")).is_none() {
                continue;
            }
            presses(&mut played, action);
            let rt = &played.rt;
            assert!(
                rt.state.chat_sends.as_ref().unwrap().is_empty(),
                "{action} sent a caption without its picture"
            );
            assert!(rt.state.chat_send_operations.is_empty(), "{action}");
            assert_eq!(times(rt, WORDS), 1, "{action} left the message alone");
            assert_eq!(
                times(rt, "This computer doesn’t have the original files."),
                1
            );
        }
        let rt = &played.rt;
        assert!(rect_of(rt, &format!("sent-delete-{ID}")).is_some());
        presses(&mut played, "delete");
        assert_eq!(
            played.rt.state.chat_send_operations,
            [take_back_operation(&played.chat.1, ID)]
        );
    }
}

/// A press can be checked while a more complete chat entry arrives. The
/// original chat entry stays put even if the computer confirms the earlier press.
#[test]
fn a_stale_retry_cannot_withdraw_a_refused_phone_picture() {
    use crate::source::screen_reader::Recorder;
    use alfonso_core::wire::Link;
    use rune::accesskit::Action;
    use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

    for action in ["retry", "edit"] {
        for gains_file in [false, true] {
            let (mut played, opened) = with_refused(Level::Work, false);
            played.rests();
            played.rt.update(|s, _| {
                *s.data.link = Link::Connected {
                    modules: 2,
                    ready: 2,
                };
                s.data.sign_ins_transport_epoch = Some(8);
                s.screen_reader.recorded = Some(Recorder::new(8));
            });
            let key = format!("sent-{action}-{ID}");
            assert!(played.rt.accessibility_action(&key, Action::Click, None));
            played.rt.frame(0.);
            let recorded = played.rt.state.screen_reader.recorded.as_ref().unwrap();
            assert_eq!(recorded.asks.len(), 1, "one confirmation for {action}");
            assert!(played.rt.state.chat_send_operations.is_empty());

            if gains_file {
                let mut update = news(&opened);
                update.after = Some(update.as_of);
                update.as_of += 1;
                update.entries[0].rev = update.as_of;
                update.entries[0].content = refused_photo().as_object().unwrap().clone();
                played.hears(&update);
            }
            let rt = &mut played.rt;
            let now = crate::gate::now(&rt.state);
            let recorded = rt.state.screen_reader.recorded.as_mut().unwrap();
            let waited = recorded.asks[0].answer(Outcome::Confirmed { window_ms: 0 }, now);
            settle(rt, 5);
            let sent = rt.state.chat_sends.as_ref().unwrap();
            if gains_file {
                assert!(
                    rt.state.chat_send_operations.is_empty(),
                    "stale {action} took the picture back"
                );
                assert!(sent.is_empty());
                assert!(rt.state.data.outbox.sent.is_empty());
                assert_eq!(times(rt, WORDS), 1);
            } else {
                assert!(waited);
                assert_eq!(rt.state.chat_send_operations.len(), 1, "confirmed {action}");
                assert_eq!(sent.len(), usize::from(action == "retry"));
            }
        }
    }
}

#[test]
fn a_complete_phone_text_with_an_empty_file_list_can_still_be_sent_once() {
    let mut played = remote_message(
        Level::Work,
        json!({"text":WORDS,"state":"unsent","reason":"error","parts":[]}),
    );
    presses(&mut played, "retry");
    let state = &played.rt.state;
    let [went] = state.chat_sends.as_deref().unwrap() else {
        panic!("expected one retry")
    };
    assert_eq!(went.text, WORDS);
    assert!(went.files.is_empty());
    assert_eq!(state.chat_send_operations.len(), 1);
}

/// A complete text-only message sent from the phone.
#[test]
fn a_refused_message_of_another_device_is_sent_again_with_its_words_alone() {
    let (mut played, _) = with_refused(Level::Work, false);
    let session = played.chat.1.clone();
    crate::gate::take_authorized();
    // The refused one stays until the list says that it is gone, and a second
    // press in that moment sends nothing.
    for _ in 0..2 {
        presses(&mut played, "retry");
    }

    let state = &played.rt.state;
    let [went] = state.chat_sends.as_deref().unwrap() else {
        panic!("it went once");
    };
    assert_eq!((went.text.as_str(), went.files.len()), (WORDS, 0));
    assert_eq!(went.session, session);
    assert_ne!(went.id, ID);
    let expected = send_in_place_operation(send_operation(&session, WORDS, &[]), ID);
    assert_eq!(state.chat_send_operations, std::slice::from_ref(&expected));
    assert_eq!(crate::gate::take_authorized(), [expected]);
}

#[test]
fn a_refused_message_of_another_device_says_why_and_its_words_can_be_edited() {
    let (mut played, _) = with_refused(Level::Work, false);
    let why = "This Fonso was restarting and didn\u{2019}t come back in time.";
    assert_eq!(times(&played.rt, why), 1);
    let session = played.chat.1.clone();
    crate::gate::take_authorized();
    presses(&mut played, "edit");
    let state = &played.rt.state;
    let written = state.chat_composers.get(&played.agent).unwrap();
    assert_eq!(written.draft.draft().text, WORDS);
    assert!(state.chat_sends.as_ref().unwrap().is_empty());
    // The refused one goes from the chat, on every device.
    assert_eq!(
        crate::gate::take_authorized(),
        [take_back_operation(&session, ID)]
    );
}

#[test]
fn a_window_that_only_looks_sends_no_words_of_another_device_again() {
    let (mut played, _) = with_refused(Level::Work, false);
    played
        .rt
        .update(|s, _| s.windows.first_mut().gate.look_only());
    crate::gate::take_authorized();
    presses(&mut played, "retry");
    let state = &played.rt.state;
    assert!(state.chat_sends.as_ref().unwrap().is_empty());
    assert!(state.chat_send_operations.is_empty() && state.data.outbox.sent.is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

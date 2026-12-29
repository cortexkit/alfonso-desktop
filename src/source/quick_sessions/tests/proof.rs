//! What a chat's reads and presses are worth once the proof of its row went,
//! even for a moment: everything asked for before counts for nothing after,
//! in every window.

use super::super::chats::{self, Step};
use super::*;
use crate::source::quick_sessions::recorders::Archive;
use crate::state::FIRST;
use alfonso_core::wire::quick_chat::QuickChatKey;

/// Studio's one session shown in window 1, before anything of its chat was
/// answered.
fn shown() -> (Rig, Arc<Recorder>, QuickChatKey) {
    let mut rig = Rig::new();
    let a = rig.pair("fa", A);
    a.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    rig.show_sessions(1, true);
    rig.until("Studio's row", |rig| rig.rows(1, A) == ["qs_a"]);
    rig.ready_paired(A, &a);
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-02-details");
    let page = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/phone-reader-quick-session-v1/model-runner-01-page.json");
    let page = serde_json::from_slice(&std::fs::read(page).unwrap()).unwrap();
    a.script.queue_list(&page);
    a.take_captured();
    let mut chat = None;
    rig.rt
        .update(|s, _| chat = chats::show(s, FIRST, &row_key(A, "qs_a")));
    let chat = chat.expect("the chat shows");
    (rig, a, chat)
}

/// Waits, with no pass meanwhile, until the chat's details were asked for
/// and their answer is on its way to the next pass.
fn answered(a: &Recorder) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut asked = false;
    while !asked {
        assert!(std::time::Instant::now() < deadline, "no details read");
        asked = a.take_captured().iter().any(|got| {
            serde_json::from_slice::<Value>(&got.body).unwrap()["method"] == "session.details"
        });
        thread::sleep(Duration::from_millis(5));
    }
    thread::sleep(Duration::from_millis(30));
}

/// The chat's details are answered after the proof of its row went and came
/// back: what they let the app do was read under the old proof, so they let
/// it do nothing. With no such loss the very same answer counts.
#[test]
fn details_read_before_a_lost_proof_count_for_nothing_after_it() {
    for lost in [false, true] {
        let (mut rig, a, chat) = shown();
        rig.poll_once();
        answered(&a);
        if lost {
            let gone = chat.clone();
            rig.rt
                .update(move |s, _| s.data.quick_sessions.chats.withdraw(&gone));
        }
        rig.settle();
        assert!(rig.host().engine().proves(&row_key(A, "qs_a"), &chat));
        assert_eq!(rig.host().chats.details(&chat).is_some(), !lost);
        rig.rt.update(|s, _| {
            chats::field(s, FIRST, &chat, None).insert("hello");
            chats::keep(s, FIRST, &chat);
            assert_eq!(chats::send::held_back(s, FIRST, &chat), lost);
        });
    }
}

/// A message pressed for in window 1 before the proof went never goes after
/// it is back; a new press sends it, as the same message.
#[test]
fn a_press_made_before_a_lost_proof_sends_nothing_after_it() {
    let (mut rig, _a, chat) = shown();
    rig.until("the chat followed", |rig| {
        rig.host().chats.held_route(&chat).is_some()
    });
    let mut pressed = None;
    rig.rt.update(|s, _| {
        chats::field(s, FIRST, &chat, None).insert("hello");
        chats::keep(s, FIRST, &chat);
        let (from, route) = chats::review(s, FIRST, &chats::at(s, FIRST, &chat)).unwrap();
        pressed = chats::begin_send(s, &from, &route);
        s.data.quick_sessions.chats.withdraw(&chat);
    });
    let pressed = pressed.expect("a press taken");
    rig.settle();
    rig.rt.update(|s, _| {
        assert_eq!(
            s.data.quick_sessions.chats.take_settled(),
            [chats::Settled::NotSent(pressed.clone())]
        );
        assert!(chats::dispatch_step(s, &pressed, &Step::Send).is_none());
        let (_, route) = chats::review(s, FIRST, &chats::at(s, FIRST, &chat)).unwrap();
        let again = chats::retry(s, &pressed, &route).expect("a new press");
        assert_eq!(again.number(), pressed.number());
        assert!(chats::dispatch_step(s, &again, &Step::Send).is_some());
    });
}

/// The pass looks at the proof between every two of the list's answers, so
/// one that went and is back by the end of the pass is known to have gone.
/// A chat that was never proved has nothing to lose.
#[test]
fn a_proof_that_goes_and_comes_back_within_a_pass_is_known_to_have_gone() {
    let (mut rig, _a, chat) = shown();
    rig.rt.update(|s, _| {
        let host = &mut s.data.quick_sessions;
        let proved = chats::ShownChat {
            row: row_key(A, "qs_a"),
            chat: chat.clone(),
        };
        let never = chats::ShownChat {
            row: row_key(A, "qs_other"),
            chat: chat.clone(),
        };
        host.proofs.watch(&host.engine, vec![proved.clone()]);
        host.proofs.look(&host.engine);
        assert!(host.proofs.take_withdrawn().is_empty(), "it stood");
        // An engine that holds no list proves nothing.
        let empty = Sessions::new(7);
        host.proofs.look(&empty);
        host.proofs.look(&host.engine);
        let gone = host.proofs.take_withdrawn();
        assert!(gone.len() == 1 && gone.contains(&chat), "{gone:?}");
        host.proofs.watch(&host.engine, vec![never]);
        host.proofs.look(&empty);
        assert!(host.proofs.take_withdrawn().is_empty());
    });
}

/// Two windows on one session read it once between them, and one that shows
/// it later reads nothing more.
#[test]
fn two_windows_on_one_session_read_it_once() {
    let (mut rig, a, chat) = shown();
    rig.rt.update(|s, _| {
        s.open_test_window("w2");
        s.open_test_window("w3");
        let w2 = s.windows.id(Some("w2")).unwrap();
        chats::show(s, w2, &row_key(A, "qs_a")).unwrap();
    });
    rig.until("the chat's details", |rig| {
        rig.host().chats.details(&chat).is_some()
    });
    rig.rt.update(|s, _| {
        let w3 = s.windows.id(Some("w3")).unwrap();
        chats::show(s, w3, &row_key(A, "qs_a")).unwrap();
    });
    rig.settle();
    let asked: Vec<String> = a
        .take_captured()
        .into_iter()
        .map(|got| serde_json::from_slice::<Value>(&got.body).unwrap())
        .filter(|body| body["params"]["session"] == chat.session())
        .map(|body| body["method"].as_str().unwrap().to_owned())
        .collect();
    for method in ["session.details", "session.chat_watch"] {
        let count = asked.iter().filter(|sent| *sent == method).count();
        assert_eq!(count, 1, "{method} in {asked:?}");
    }
}

/// A read of the details that failed goes again by itself: one refusal while
/// a service starts must not leave the box without files and Stop until the
/// link changes.
#[test]
fn details_that_could_not_be_read_are_asked_for_again() {
    let mut rig = Rig::new();
    let a = rig.pair("fa", A);
    a.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    rig.show_sessions(1, true);
    rig.until("Studio's row", |rig| rig.rows(1, A) == ["qs_a"]);
    rig.ready_paired(A, &a);
    a.script
        .queue_refusal("session.details", "module_unavailable");
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-02-details");
    let mut chat = None;
    rig.rt
        .update(|s, _| chat = chats::show(s, FIRST, &row_key(A, "qs_a")));
    let chat = chat.expect("the chat shows");
    rig.settle();
    assert_eq!(rig.host().chats.details(&chat), None, "the refusal");
    rig.until("the details of the second read", |rig| {
        rig.host().chats.details(&chat).is_some()
    });
}

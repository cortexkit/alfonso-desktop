//! Chats kept apart: two computers holding a session with the same harness
//! and session id, an ordinary chat read by that same pair, an app restart,
//! a computer that can't be reached, a fault elsewhere, and a persona save
//! that leaves the computer's choices unverified.

use alfonso_core::wire::transcript::Key as Pair;
use serde_json::json;

use super::sends::next_id;
use super::*;
use crate::chat::quick::{ALERT, CHECK_AGAIN};
use crate::source::quick_sessions::chats::send::SEND;
use crate::source::quick_sessions::chats::{self, Chats};
use crate::source::quick_sessions::recorders::row;
use crate::source::quick_sessions::tests::{B, key};

/// The pair both computers' sessions and the ordinary chat share.
fn pair() -> Pair {
    ("broca".into(), "quick-session-chat".into())
}

/// The watches of a chat's list that `recorder` carried since last asked, by
/// their params.
fn lists_opened(recorder: &Recorder) -> Vec<Value> {
    recorder
        .take_captured()
        .into_iter()
        .map(|got| serde_json::from_slice::<Value>(&got.body).unwrap())
        .filter(|body| body["method"] == "session.chat_watch")
        .map(|body| body["params"].clone())
        .collect()
}

/// Holds the ordinary chat of `pair()`, as the recorded page has it.
pub(in super::super) fn ordinary(rig: &mut Rig) {
    let page = recorded_page(Runner::ModelRunner, |_| {});
    rig.rt.update(|s, _| {
        let list = alfonso_chat::list::sample::Sample::of_page(&page);
        s.data.hold_chat_list(&pair(), &list);
    });
}

#[test]
fn two_computers_with_one_pair_and_an_ordinary_chat_stay_apart_and_after_a_restart() {
    let mut rig = connected((1280., 800.));
    let a = rig.pair("fa", A);
    let b = rig.pair("fb", B);
    a.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    b.script.set_rows(vec![row(B, "Desk", "qs_b")]);
    rig.until("both rows listed", |rig| {
        rig.rows(1, A) == ["qs_a"] && rig.rows(1, B) == ["qs_b"]
    });
    rig.ready_paired(A, &a);
    rig.ready_paired(B, &b);
    ordinary(&mut rig);
    rig.rt.update(|s, _| s.open_test_window("w2"));
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    queue_chat(&b, Runner::ModelRunner, Archive::ChatV1);
    a.take_captured();
    b.take_captured();

    // Window 1 shows Studio's chat by a press on its row; window w2 Desk's.
    click_row(&mut rig.rt, A, "qs_a");
    let studio = shown(&rig).expect("Studio's chat");
    rig.rt.update(|s, _| {
        let w2 = s.windows.id(Some("w2")).unwrap();
        assert!(crate::source::quick_sessions::area::open_chat(
            s,
            w2,
            &row_key(B, "qs_b")
        ));
    });
    let desk = shown_in(&rig.rt.state, Some("w2")).expect("Desk's chat");
    assert_eq!((studio.pair(), desk.pair()), (pair(), pair()));
    assert_ne!(studio, desk);
    rig.until("both chats read", |rig| {
        [&studio, &desk].iter().all(|chat| held(rig, chat) > 0)
    });
    // Each read over its own computer's link alone.
    for recorder in [&a, &b] {
        let reads = lists_opened(recorder);
        assert_eq!(reads.len(), 1, "one read over each link");
        assert_eq!(
            (&reads[0]["harness"], &reads[0]["session"]),
            (&json!("broca"), &json!("quick-session-chat"))
        );
    }
    // Each is drawn from its own subject and held under a name of its own.
    let subjects = [
        crate::chat::subject::Subject::quick(&studio),
        crate::chat::subject::Subject::quick(&desk),
    ];
    assert_ne!(subjects[0].key(), subjects[1].key());
    let names = [studio.listed(), desk.listed(), pair()];
    let once: std::collections::HashSet<_> = names.iter().collect();
    assert_eq!(once.len(), 3);
    for name in &names {
        assert!(rig.rt.state.data.held_chat_list(name).is_some(), "{name:?}");
    }
    assert!(
        rig.rt
            .state
            .chats_in_sight()
            .iter()
            .all(|(subject, _)| !matches!(subject, crate::chat::subject::Subject::Quick(_)))
    );

    // Each window's words are its own, and a send from Studio's chat goes
    // over Studio's link alone.
    type_words(&mut rig.rt, &studio, "to Studio");
    rig.rt.update(|s, _| {
        let w2 = s.windows.id(Some("w2")).unwrap();
        chats::field(s, w2, &desk, None).insert("to Desk");
        chats::keep(s, w2, &desk);
    });
    let w2 = rig.rt.state.windows.number(Some("w2"));
    assert_eq!(box_words(&rig, &studio).as_deref(), Some("to Studio"));
    assert_eq!(box_words(&rig, &desk), None);
    a.take_captured();
    b.take_captured();
    next_id(&mut rig, "quick-second");
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-03-send");
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SEND);
    until_accepted(&mut rig, &studio, "Studio's message accepted");
    assert_eq!(writes(&a).len(), 1);
    assert!(writes(&b).is_empty(), "Studio's message went to Desk");
    assert_eq!(
        rig.host()
            .chats
            .draft(w2, &desk)
            .map(|draft| draft.words.after.text.clone())
            .as_deref(),
        Some("to Desk")
    );

    // The app starts again: no words, nothing pressed for and no route
    // comes back, nothing is sent again, and each chat is read again only
    // over its owner's link as it stands now.
    back(&mut rig.rt);
    rig.rt.update(|s, _| {
        let w2 = s.windows.id(Some("w2")).unwrap();
        crate::source::quick_sessions::area::leave(s, w2);
        s.data.quick_sessions.chats = Chats::default();
    });
    let quick = &rig.host().chats;
    assert!(quick.draft(1, &studio).is_none() && quick.draft(w2, &desk).is_none());
    assert_eq!(
        quick.pending(&studio).count() + quick.pending(&desk).count(),
        0
    );
    assert!(quick.held_route(&studio).is_none() && quick.held_route(&desk).is_none());
    a.take_captured();
    b.take_captured();
    rig.settle();
    assert!(
        writes(&a).is_empty() && writes(&b).is_empty(),
        "a write replayed"
    );
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    click_row(&mut rig.rt, A, "qs_a");
    rig.until("Studio's chat followed again", |rig| {
        rig.host().chats.held_route(&studio).is_some()
    });
    assert_eq!(lists_opened(&a).len(), 1);
    assert!(lists_opened(&b).is_empty());
}

/// Studio's link goes: the chat is away, keeps its last copy and its words,
/// and sends nothing; Check again reads that same chat and writes nothing,
/// and a chat whose own read can't reach its computer is away too.
#[test]
fn away_keeps_the_last_copy_and_the_words_and_check_again_reads_the_same_chat() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    type_words(&mut rig.rt, &chat, "Keep this draft until Studio is back.");
    rig.link("fa", None);
    rig.until("the chat away", |rig| element(&rig.rt, ALERT).is_some());
    assert!(drawn_text(
        &rig.rt,
        "Studio can\u{2019}t be reached. This is the last copy of the chat."
    ));
    assert!(
        drawn_text(&rig.rt, "The sample shelf is ready."),
        "the last copy"
    );
    assert_eq!(
        box_words(&rig, &chat).as_deref(),
        Some("Keep this draft until Studio is back.")
    );
    a.take_captured();
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SEND);
    crate::screen_tests::physical_return(&mut rig.rt);
    click_key(&mut rig.rt, CHECK_AGAIN);
    rig.settle();
    assert!(a.take_captured().is_empty(), "an away chat used its link");
    assert!(element(&rig.rt, ALERT).is_some());
}

#[test]
fn check_again_reads_a_chat_whose_own_read_could_not_reach_it() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    // Nothing answers the chat's first read.
    click_row(&mut rig.rt, A, "qs_a");
    rig.until("the chat away", |rig| element(&rig.rt, ALERT).is_some());
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    a.take_captured();
    click_key(&mut rig.rt, CHECK_AGAIN);
    rig.until("the chat read again", |rig| {
        drawn_text(&rig.rt, "The sample shelf is ready.")
    });
    assert!(element(&rig.rt, ALERT).is_none());
    let carried = a.take_captured();
    assert!(
        carried.iter().all(|got| got.kind != Kind::Change(None)),
        "Check again wrote"
    );
    assert!(carried.iter().any(|got| {
        serde_json::from_slice::<Value>(&got.body).unwrap()["method"] == "session.chat_watch"
    }));
}

/// Another computer the list holds can't be reached: the chat on Studio
/// is not away, and its box still sends.
#[test]
fn a_fault_elsewhere_never_marks_a_reachable_chat_away() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    let _b = rig.pair("fb", B);
    rig.link("fb", None);
    rig.settle();
    assert!(element(&rig.rt, ALERT).is_none());
    a.take_captured();
    next_id(&mut rig, "quick-second");
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-03-send");
    type_words(&mut rig.rt, &chat, "And the second shelf?");
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SEND);
    until_accepted(&mut rig, &chat, "the message accepted");
    assert_eq!(writes(&a).len(), 1);
}

/// A persona save whose result leaves Studio's choices unverified never
/// locks the existing session's box: a later message and Stop still go.
#[test]
fn an_unverified_persona_save_never_locks_an_existing_sessions_send_or_stop() {
    // The later recording's details offer files as well.
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV2);
    let reply =
        serde_json::to_vec(&crate::source::quick_sessions::recorders::personas_reply()).unwrap();
    let mut outcome = None;
    rig.with_engine(|engine| {
        let owner = key(A);
        let (ticket, _) = engine.request_personas(&owner).expect("a persona read");
        engine.personas_reply(&ticket, Ok(&reply));
        let mut draft = engine.edit_personas(&owner).expect("an editor");
        let press = engine.review_personas(&mut draft).expect("a reviewed save");
        let (ticket, _) = engine.press_personas(&mut draft, &press).expect("a save");
        outcome = engine.save_personas_reply(&ticket, Ok(b"not a reply"));
    });
    assert_eq!(
        outcome,
        Some(alfonso_core::panes::quick_sessions::SaveOutcome::Malformed)
    );

    a.take_captured();
    next_id(&mut rig, "quick-second");
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-03-send");
    type_words(&mut rig.rt, &chat, "And the second shelf?");
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SEND);
    until_accepted(&mut rig, &chat, "the message accepted");
    assert_eq!(writes(&a).len(), 1, "an unverified save locked Send");

    running(&mut rig, &a, &chat, "run-quick");
    rig.until("Stop offered", |rig| {
        element(&rig.rt, crate::source::quick_sessions::chats::stop::STOP).is_some()
    });
    assert!(element(&rig.rt, "attach").is_some());
}

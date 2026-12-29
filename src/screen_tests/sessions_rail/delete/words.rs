//! The words windows hold for a session that is deleted, the messages
//! pressed for in it, and the chats beside it that keep theirs.

use super::*;
use crate::screen_tests::physical_return;
use crate::screen_tests::sessions_rail::chat::{
    self, apart, connected, field, files, sends, shown_in,
};
use crate::source::quick_sessions::area::open_chat;
use crate::source::quick_sessions::chats::send::SEND;
use crate::source::quick_sessions::chats::{self, Outcome};
use crate::source::quick_sessions::recorders::row;

/// Runs `act` in the second window, whose key is `key`.
fn there<R>(rig: &mut Rig, key: &str, act: impl FnOnce(&mut Runtime<App>) -> R) -> R {
    rig.rt.with_window(key, act).expect("the second window")
}

/// A second window showing session `id` of computer `owner`, by its key.
fn second_window(rig: &mut Rig, owner: &'static str, id: &'static str) -> String {
    crate::windows::let_tests_open_windows();
    rig.rt.update(crate::windows::new_window);
    let key = rig.rt.shared_window_keys()[0].to_owned();
    there(rig, &key, |window| {
        window.update(move |s, tx| {
            let which = s.windows.id_of(tx.window_key());
            *s.windows.get_mut(which).quick_sessions =
                crate::source::quick_sessions::WindowChoice {
                    sessions: true,
                    ..Default::default()
                };
            assert!(open_chat(s, which, &row_key_of(owner, id)));
        });
        settle(window, 3);
    });
    key
}

/// Typing changes nothing in the words of `chat` in window 1, which can be
/// selected and copied; Return there sends nothing.
fn locked_words(rig: &mut Rig, chat: &QuickChatKey, a: &Recorder, words: &str) {
    let field = field(&rig.rt, chat);
    focus(&mut rig.rt, &field);
    rig.rt.key(KeyEvent {
        key: Key::Text("x".into()),
        mods: Mods::default(),
    });
    settle(&mut rig.rt, 2);
    assert_eq!(box_words(rig, chat).as_deref(), Some(words), "typed over");
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    rig.rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: command,
    });
    settle(&mut rig.rt, 2);
    let edit = |rig: &Rig| {
        rig.host()
            .chats
            .draft(1, chat)
            .map(|draft| draft.words.after.range())
    };
    assert_eq!(edit(rig), Some((0, words.len())), "the words select whole");
    settle_gate(&mut rig.rt);
    physical_return(&mut rig.rt);
    rig.settle();
    assert_eq!(box_words(rig, chat).as_deref(), Some(words));
    assert!(
        writes(a).is_empty(),
        "a session that is gone was written to"
    );
    assert!(element(&rig.rt, SEND).is_some_and(|send| send.disabled));
    assert_eq!(shown(rig).as_ref(), Some(chat), "Return left the page");
}

/// The words the deleting window saw as it pressed go with the session;
/// words written since keep its page, with the notice, locked.
#[test]
fn words_written_since_the_press_keep_the_deleting_windows_page() {
    let Chat { mut rig, a, chat } = showing_chat();
    type_words(&mut rig.rt, &chat, "Seen as I deleted it");
    ask(&mut rig.rt);
    a.script.queue_reply(Archive::QuickSessions, "delete");
    a.script.set_rows(vec![]);
    confirm(&mut rig.rt);
    rig.until("the session gone", |rig| !is_listed(rig));
    rig.settle();
    back_on_the_page(&rig);
    assert_eq!(
        box_words(&rig, &chat),
        None,
        "the words outlived their chat"
    );

    let Chat { mut rig, a, chat } = showing_chat();
    let receipt = a.hold_next("session.delete");
    a.script.queue_reply(Archive::QuickSessions, "delete");
    ask(&mut rig.rt);
    confirm(&mut rig.rt);
    click_key(&mut rig.rt, CANCEL);
    type_words(&mut rig.rt, &chat, "Written since");
    a.script.set_rows(vec![]);
    a.take_captured();
    receipt.send(()).unwrap();
    rig.until("the session gone", |rig| !is_listed(rig));
    rig.settle();
    keeps_the_page(&mut rig, &chat, true);
    locked_words(&mut rig, &chat, &a, "Written since");
    nothing_stored(&mut rig, &chat);
}

/// Another window's receipt: this window keeps its page and its words, and
/// so does one that wrote none, while the window that deleted goes Back.
#[test]
fn other_windows_keep_their_page_and_words() {
    let Chat { mut rig, a, chat } = showing_chat();
    type_words(&mut rig.rt, &chat, "Mine to keep");
    let b = second_window(&mut rig, A, ROW);
    a.take_captured();
    a.script.queue_reply(Archive::QuickSessions, "delete");
    a.script.set_rows(vec![]);
    there(&mut rig, &b, |window| {
        ask(window);
        window.update(|s, tx| {
            let now = crate::gate::now(s);
            let which = s.windows.id_of(tx.window_key());
            *s.windows.get_mut(which).gate = alfonso_core::gate::Gate::settled(now);
        });
        click_key(window, CONFIRM);
    });
    rig.until("the session gone", |rig| !is_listed(rig));
    there(&mut rig, &b, |window| {
        settle(window, 4);
        let which = window.state.windows.id(Some(&b)).unwrap();
        assert!(
            shown_in(&window.state, which).is_none(),
            "the deleting window stayed"
        );
        assert!(element(window, IDENTITY).is_none());
    });
    keeps_the_page(&mut rig, &chat, true);
    assert_eq!(sent(&a).len(), 1);
    locked_words(&mut rig, &chat, &a, "Mine to keep");
}

/// A message pressed for as its session goes: one no step of which went is
/// dropped and said not to be sent, one that went unanswered may have
/// arrived, and so may one whose upload had begun. None goes on or again,
/// and the late answer changes nothing.
#[test]
fn a_message_on_its_way_settles_when_its_session_goes() {
    // Held back before its first step.
    let Chat { mut rig, a, chat } = showing_chat();
    type_words(&mut rig.rt, &chat, "Not on its way yet");
    let waiting = chat.clone();
    rig.rt.update(move |s, _| {
        let at = chats::at(s, crate::state::FIRST, &waiting);
        let (from, route) = chats::review(s, crate::state::FIRST, &at).expect("reviewed");
        chats::begin_send(s, &from, &route).expect("pressed for");
    });
    deleted_elsewhere(&a);
    rig.until("the session gone", |rig| !is_listed(rig));
    keeps_the_page(&mut rig, &chat, true);
    assert!(drawn_text(&rig.rt, quick_deleted::NOT_SENT));
    assert_eq!(outcome(&rig, &chat), Some(Outcome::NotSent));
    assert!(rig.host().chats.pending(&chat).next().is_none());
    locked_words(&mut rig, &chat, &a, "Not on its way yet");

    // Out and unanswered.
    let Chat { mut rig, a, chat } = showing_chat();
    let answer = a.hold_next("session.enqueue_user_message");
    sends::next_id(&mut rig, "quick-second");
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-03-send");
    type_words(&mut rig.rt, &chat, "Already out");
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SEND);
    assert!(rig.host().chats.sending(1, &chat));
    assert_eq!(writes(&a).len(), 1);
    deleted_elsewhere(&a);
    rig.until("the session gone", |rig| !is_listed(rig));
    keeps_the_page(&mut rig, &chat, true);
    assert!(drawn_text(&rig.rt, quick_deleted::MAY_HAVE_ARRIVED));
    assert!(!rig.host().chats.sending(1, &chat));
    answer.send(()).unwrap();
    rig.settle();
    assert_eq!(
        box_words(&rig, &chat).as_deref(),
        Some("Already out"),
        "a late answer took the words"
    );
    assert_eq!(outcome(&rig, &chat), Some(Outcome::PossiblyReceived));
    locked_words(&mut rig, &chat, &a, "Already out");

    // An upload begun: no further step goes.
    let mut opened = opened(Runner::ModelRunner, Archive::ChatV2);
    let (rig, a, chat) = (&mut opened.rig, &opened.a, &opened.chat);
    files::put_recorded_picture(rig, chat, Runner::ModelRunner);
    type_words(&mut rig.rt, chat, "What's on this picture?");
    a.take_captured();
    let begun = a.hold_next("upload.begin");
    for sample in ["06-upload-begin", "07-upload-chunk", "08-upload-finish"] {
        a.script
            .queue_reply(Archive::ChatV2, &Runner::ModelRunner.sample(sample));
    }
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SEND);
    assert!(rig.host().chats.sending(1, chat));
    deleted_elsewhere(a);
    rig.until("the session gone", |rig| !is_listed(rig));
    begun.send(()).unwrap();
    rig.settle();
    let went: Vec<String> = writes(a).into_iter().map(|(method, _, _)| method).collect();
    assert_eq!(went, ["upload.begin"], "a step went after the deletion");
    assert_eq!(outcome(rig, chat), Some(Outcome::PossiblyReceived));
    assert!(drawn_text(&rig.rt, "picture.png"), "the file's name stays");
}

/// What window 1's box over `chat` says of its last message.
fn outcome(rig: &Rig, chat: &QuickChatKey) -> Option<Outcome> {
    rig.host()
        .chats
        .draft(1, chat)
        .and_then(|draft| draft.outcome.clone())
}

/// A chat is read by a pair: the program that runs it (its harness) and its
/// session id. Here two computers each hold a session of the same pair, and
/// an ordinary chat is read by that pair too. Deleting Studio's session
/// leaves the other computer's row, chat, words, saved copy and route, and
/// the ordinary chat, as they were.
#[test]
fn deleting_one_session_leaves_the_chats_that_share_its_pair() {
    let mut rig = connected((1280., 800.));
    let a = rig.pair("fa", A);
    let b = rig.pair("fb", B);
    a.script.set_rows(vec![row(A, "Studio", ROW)]);
    b.script.set_rows(vec![row(B, "Desk", "qs_b")]);
    rig.until("both rows listed", |rig| {
        rig.rows(1, A) == [ROW] && rig.rows(1, B) == ["qs_b"]
    });
    rig.ready_paired(A, &a);
    rig.ready_paired(B, &b);
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    queue_chat(&b, Runner::ModelRunner, Archive::ChatV1);
    click_row(&mut rig.rt, B, "qs_b");
    let desk = shown(&rig).expect("Desk's chat");
    type_words(&mut rig.rt, &desk, "to Desk");
    let ordinary = |rig: &Rig| {
        let data = &rig.rt.state.data;
        let is_held = data.held_chat_list(&desk.pair()).is_some();
        is_held.then(|| data.chat_list_revision(&desk.pair()))
    };
    apart::ordinary(&mut rig);
    let before = ordinary(&rig);
    assert!(before.is_some());
    click_row(&mut rig.rt, A, ROW);
    let studio = shown(&rig).expect("Studio's chat");
    assert_eq!(studio.pair(), desk.pair());
    assert_ne!(studio, desk);
    until_drawn(&mut rig, "The sample shelf is ready.");
    let (gone, kept) = (saved_copy(&mut rig, &studio), saved_copy(&mut rig, &desk));
    a.take_captured();
    b.take_captured();

    ask(&mut rig.rt);
    a.script.queue_reply(Archive::QuickSessions, "delete");
    a.script.set_rows(vec![]);
    confirm(&mut rig.rt);
    rig.until("Studio's session gone", |rig| rig.rows(1, A).is_empty());
    rig.settle();
    assert_eq!(sent(&a).len(), 1);
    assert!(writes(&b).is_empty(), "Desk was written to");
    assert_eq!(copy_of(&rig, &studio), gone);
    assert!(!gone.exists() && kept.exists());
    assert_eq!(rig.rows(1, B), ["qs_b"]);
    // The window went Back to Desk's chat, as it was.
    assert_eq!(shown(&rig).as_ref(), Some(&desk));
    assert_eq!(box_words(&rig, &desk).as_deref(), Some("to Desk"));
    rig.until("Desk's chat followed", |rig| {
        rig.host().chats.held_route(&desk).is_some()
    });
    assert!(rig.host().chats.sendable(&desk));
    assert!(chat::held(&rig, &desk) > 0);
    assert_eq!(ordinary(&rig), before, "the ordinary chat changed");
}

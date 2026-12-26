//! Deleting a quick session in a real window, driven as a person drives it:
//! the session's actions opened from its chat's header, Delete session…, and
//! the sheet's red button. The session's computer is a recording link; every
//! delete is captured there and answered from the recorded receipt, or as a
//! test decides.
//!
//! `outcomes` covers how a delete ends and what its window does then,
//! `elsewhere` a session that goes without this window's delete, `words` the
//! words and messages of the windows that show it, and `visits` a sheet whose
//! showing of the session, or whose proof of it, went before the press.
//! `own_folder` is about a session whose own folder goes with it.

use std::path::PathBuf;

use super::chat::{
    Chat, Runner, back, box_words, drawn_text, identity, opened, prompt, queue_chat, settle_gate,
    sheet, shown, type_words, until_drawn, writes,
};
use super::*;
use crate::chat::quick::{IDENTITY, MORE};
use crate::chat::quick_deleted::{self, NOTICE};
use crate::dialog::{Dialog, SURFACE};
use crate::rail::panel::{FIRST_LINE, PANEL};
use crate::rail::quick_delete::{self, CANCEL, OUTCOME};
use crate::source::quick_sessions::area;
use crate::source::quick_sessions::deletes::{CONFIRM, Stage, operation};
use crate::source::quick_sessions::recorders::{Archive, row_of};
use alfonso_core::wire::quick_chat::QuickChatKey;

mod elsewhere;
mod outcomes;
mod own_folder;
mod visits;
mod words;

/// The id of the session [`opened`] shows, on Studio.
const ROW: &str = "qs_a";

/// Studio's session's chat shown in window 1, read, with a copy of it on disk in
/// the isolated cache.
fn showing_chat() -> Chat {
    let mut chat = opened(Runner::ModelRunner, Archive::ChatV1);
    saved_copy(&mut chat.rig, &chat.chat);
    chat.a.take_captured();
    chat
}

/// Keeps a copy of `chat`, which is held, in the isolated cache, and gives its
/// path.
pub(super) fn saved_copy(rig: &mut Rig, chat: &QuickChatKey) -> PathBuf {
    let folder = rig.interaction_cache().expect("an isolated cache");
    let folder = folder.join("chats");
    let listed = chat.listed();
    rig.rt.update(move |s, _| {
        s.data.keep_chat_lists_in(Some(&folder));
        s.chat_screens.copies = Some(folder);
        s.data.write_chat_copy(&listed);
    });
    let path = copy_of(rig, chat);
    assert!(path.exists(), "no copy was written");
    path
}

/// Where `chat`'s copy lies in the isolated cache, once all that was given to the
/// disk is done.
pub(super) fn copy_of(rig: &Rig, chat: &QuickChatKey) -> PathBuf {
    rig.rt.state.data.chat_copy(&chat.listed())
}

/// The next new delete goes out under `key`, as a recording names it.
fn next_key(rig: &mut Rig, key: &str) {
    let key = key.to_owned();
    rig.rt.update(move |s, _| {
        s.data.quick_sessions.deletes.next_keys.push_back(key);
    });
}

/// Opens the delete sheet as a person does: the session's actions, then
/// Delete session….
fn ask(rt: &mut Runtime<App>) {
    click_key(rt, MORE);
    assert!(element(rt, PANEL).is_some(), "the actions open");
    click_key(rt, FIRST_LINE);
    settle(rt, 2);
    assert!(element(rt, PANEL).is_none(), "the actions close");
    assert!(element(rt, CONFIRM).is_some(), "the sheet opens");
}

/// A press on the sheet's red button, in a window long settled, and long
/// enough after any press before it that the two are no double click.
fn confirm(rt: &mut Runtime<App>) {
    rt.frame(1.);
    settle_gate(rt);
    click_key(rt, CONFIRM);
}

/// Where window 1's sheet says its delete stands; none without a sheet.
fn stage(rig: &Rig) -> Option<Stage> {
    match &*rig.rt.state.windows.first().dialog {
        Some(Dialog::QuickDelete(opened)) => Some(opened.stage),
        _ => None,
    }
}

#[track_caller]
fn until_stage(rig: &mut Rig, wanted: Stage) {
    rig.until(&format!("{wanted:?}"), |rig| stage(rig) == Some(wanted));
}

/// The deletes `recorder` carried since last asked, by their params, and
/// that nothing else was written.
#[track_caller]
fn sent(recorder: &Recorder) -> Vec<Value> {
    writes(recorder)
        .into_iter()
        .map(|(method, params, _)| {
            assert_eq!(method, "session.delete");
            params
        })
        .collect()
}

/// Whether Studio's session is still listed.
fn is_listed(rig: &Rig) -> bool {
    rig.rows(1, A).contains(&ROW.to_owned())
}

/// Studio's watch says the session is gone, and its list no longer has it.
fn deleted_elsewhere(recorder: &Recorder) {
    recorder.script.set_rows(vec![]);
    recorder.notice(&json!({"version": 1, "deleted": [ROW]}));
}

/// Window 1 keeps the page of `chat`, whose session is gone: its last copy,
/// the notice, and no box that sends.
#[track_caller]
fn keeps_the_page(rig: &mut Rig, chat: &QuickChatKey, words: bool) {
    use quick_deleted::{DELETED, KEPT, LAST_COPY};
    until_drawn(
        rig,
        &if words {
            format!("{DELETED} {LAST_COPY} {KEPT}")
        } else {
            format!("{DELETED} {LAST_COPY}")
        },
    );
    assert_eq!(shown(rig).as_ref(), Some(chat));
    assert!(element(&rig.rt, NOTICE).is_some());
    assert!(
        drawn_text(&rig.rt, "The sample shelf is ready."),
        "the last copy"
    );
    let prompt = prompt(&rig.rt);
    assert!(element(&rig.rt, &prompt).is_none(), "a box that sends");
    assert!(element(&rig.rt, quick_deleted::BOX).is_some());
    // The status bar names no key that would send, or write a message.
    assert!(drawn_text(&rig.rt, "Commands"));
    assert!(!drawn_text(&rig.rt, "New line") && !drawn_text(&rig.rt, "Write"));
    assert!(element(&rig.rt, MORE).is_some_and(|more| more.disabled));
}

/// Window 1 shows its page again, with no quick session over it.
#[track_caller]
fn back_on_the_page(rig: &Rig) {
    let window = rig.rt.state.windows.first();
    assert!(window.quick_sessions.area.is_none() && window.quick_visit.is_none());
    assert!(element(&rig.rt, IDENTITY).is_none());
}

/// Nothing of `chat` is left in the app but the words windows still hold.
#[track_caller]
fn nothing_stored(rig: &mut Rig, chat: &QuickChatKey) {
    if shown(rig).as_ref() != Some(chat) {
        let listed = chat.listed();
        rig.until("its messages let go", |rig| {
            rig.rt.state.data.held_chat_list(&listed).is_none()
        });
    }
    assert!(!rig.host().chats.sendable(chat));
    assert!(!copy_of(rig, chat).exists(), "a copy came back");
    assert!(rig.host().engine().row(&row_key_of(A, ROW)).is_none());
}

#[test]
fn deleting_asks_once_and_sends_the_recorded_delete_under_one_press() {
    let Chat { mut rig, a, chat } = showing_chat();
    crate::gate::take_authorized();
    ask(&mut rig.rt);
    // The sheet names the session, and nothing has been sent.
    for words in [
        "Quick session",
        "Delete this session?",
        "Studio \u{b7} Example \u{b7} Chat",
        quick_delete::EXPLAINS,
        "Cancel",
        "Delete session",
    ] {
        assert!(drawn_text(&rig.rt, words), "{words:?} not drawn");
    }
    assert_eq!(stage(&rig), Some(Stage::Asking));
    assert!(sent(&a).is_empty(), "asking deleted");
    assert!(crate::gate::take_authorized().is_empty());

    next_key(&mut rig, "delete-chat");
    let mut recorded = a.script.queue_reply(Archive::QuickSessions, "delete");
    recorded["params"]["id"] = json!(ROW);
    a.script.set_rows(vec![]);
    confirm(&mut rig.rt);
    rig.until("the session gone", |rig| !is_listed(rig));
    rig.settle();
    let went = sent(&a);
    assert_eq!(went, [recorded["params"].clone()]);
    assert_eq!(
        crate::gate::take_authorized(),
        [operation(&row_key_of(A, ROW))],
        "one press, one authorization"
    );
    // The deleting window went Back to its page, and nothing is left.
    assert_eq!(stage(&rig), None);
    back_on_the_page(&rig);
    nothing_stored(&mut rig, &chat);
    rig.settle();
    assert!(sent(&a).is_empty(), "a delete went again");
}

/// By keyboard alone: Return on the actions' button opens them, Return on
/// their line opens the sheet, Tab reaches Cancel then the red button, and
/// Return deletes. Escape closes the menu, and the sheet, with nothing sent
/// and the keyboard back on the button that opened them.
#[test]
fn the_keyboard_alone_asks_cancels_and_deletes() {
    let Chat { mut rig, a, .. } = showing_chat();
    focus(&mut rig.rt, MORE);
    press(&mut rig.rt, Key::Enter);
    assert_eq!(focused(&rig.rt).as_deref(), Some(FIRST_LINE));
    press(&mut rig.rt, Key::Escape);
    assert!(element(&rig.rt, PANEL).is_none());
    assert_eq!(focused(&rig.rt).as_deref(), Some(MORE));

    press(&mut rig.rt, Key::Enter);
    press(&mut rig.rt, Key::Enter);
    assert_eq!(stage(&rig), Some(Stage::Asking));
    assert_eq!(focused(&rig.rt).as_deref(), Some(SURFACE));
    // Return on the sheet itself does nothing.
    settle_gate(&mut rig.rt);
    press(&mut rig.rt, Key::Enter);
    assert_eq!(stage(&rig), Some(Stage::Asking));
    // The status bar names the sheet's one key, beside the button's words.
    let cancels = rig
        .rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some("Cancel"))
        .count();
    assert_eq!(cancels, 2, "Cancel on the button and in the status bar");
    press(&mut rig.rt, Key::Escape);
    assert_eq!(stage(&rig), None, "Escape cancels");
    assert_eq!(focused(&rig.rt).as_deref(), Some(MORE));
    rig.settle();
    assert!(sent(&a).is_empty() && is_listed(&rig));
    assert!(shown(&rig).is_some(), "Escape in the sheet left the chat");

    press(&mut rig.rt, Key::Enter);
    press(&mut rig.rt, Key::Enter);
    let mut reached = Vec::new();
    while focused(&rig.rt).as_deref() != Some(CONFIRM) {
        press(&mut rig.rt, Key::Tab);
        reached.push(focused(&rig.rt).unwrap_or_default());
        assert!(reached.len() < 5, "Tab reached {reached:?}");
    }
    assert!(reached.contains(&CANCEL.to_owned()), "{reached:?}");
    a.script.queue_reply(Archive::QuickSessions, "delete");
    a.script.set_rows(vec![]);
    settle_gate(&mut rig.rt);
    press(&mut rig.rt, Key::Enter);
    rig.until("the session gone", |rig| !is_listed(rig));
    rig.settle();
    assert_eq!(sent(&a).len(), 1);
    back_on_the_page(&rig);
}

/// A window a script drives deletes nothing, and a session whose computer
/// isn't ready for quick-session interactions, as no real one is yet, has
/// no actions to press.
#[test]
fn a_look_only_window_and_a_computer_not_ready_delete_nothing() {
    let Chat { mut rig, a, .. } = showing_chat();
    ask(&mut rig.rt);
    settle_gate(&mut rig.rt);
    rig.rt.update(|s, _| s.windows.first_mut().gate.look_only());
    a.script.queue_reply(Archive::QuickSessions, "delete");
    click_key(&mut rig.rt, CONFIRM);
    rig.settle();
    assert!(sent(&a).is_empty(), "a look-only window deleted");
    assert!(is_listed(&rig));

    // A session listed over a link nothing registered as ready: a chat can
    // be put on its page only by a test, and offers no delete.
    let mut rig = showing((1280., 800.));
    let link = rig.pair("fa", A);
    link.script
        .set_rows(vec![row_of("open-chat", A, "Studio", ROW)]);
    rig.until("the row listed", is_listed);
    let row = row_key_of(A, ROW);
    rig.rt.update(move |s, _| {
        use crate::source::quick_sessions::{chats, deletes};
        chats::show(s, crate::state::FIRST, &row).expect("the row's chat");
        let shown = area::visit(s, crate::state::FIRST)
            .expect("the chat shown")
            .shown
            .clone();
        assert!(!deletes::offered(s, crate::state::FIRST, &shown));
        assert_eq!(deletes::standing(s, &shown), (Stage::Asking, None));
    });
    assert!(sent(&link).is_empty());
}

/// A window that only looks takes the copies away from the whole run: it neither
/// writes one nor reads one.
#[test]
fn no_copy_is_written_while_a_window_only_looks() {
    let Chat { mut rig, chat, .. } = showing_chat();
    let path = copy_of(&rig, &chat);
    std::fs::remove_file(&path).unwrap();
    rig.rt.update(|s, _| s.windows.first_mut().gate.look_only());
    rig.settle();
    assert!(!rig.rt.state.data.keeps_chat_copies());
    rig.rt
        .update(move |s, _| s.data.write_chat_copy(&chat.listed()));
    rig.settle();
    assert!(!path.exists());
}

/// Who leaves the account has no paired computers any more. What was read from them
/// doesn't stay on this one, not even as the last thing a chat writes when it is
/// left.
#[test]
fn the_copy_of_a_paired_computers_session_goes_when_the_account_is_left() {
    use alfonso_fed::RuntimeState;

    let Chat { mut rig, chat, .. } = showing_chat();
    let path = copy_of(&rig, &chat);
    rig.settle();
    assert!(path.exists(), "it stays as long as the account does");
    rig.rt.update(|s, _| {
        let left = RuntimeState::NotJoined { reason: None };
        s.panes.computers.account.record_state(left);
    });
    rig.settle();
    rig.settle();
    let listed = chat.listed();
    rig.rt.update(move |s, _| s.data.write_chat_copy(&listed));
    assert!(!copy_of(&rig, &chat).exists());
}

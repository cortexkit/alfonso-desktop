//! A session that goes without this window's delete: its computer's watch
//! or a full list says so, before or after a press here; and what never
//! counts as gone.

use super::*;
use crate::source::quick_sessions::tests::{key, rows_of};
use alfonso_core::panes::quick_sessions::ScopeStatus;

/// The watch names the session deleted, or a full list no longer has it:
/// the row and the saved copy go, the open sheet closes, and the page stays
/// with the notice and the words, never as this window's own delete.
#[test]
fn a_session_deleted_elsewhere_closes_the_sheet_and_keeps_the_page() {
    for by_list in [false, true] {
        let Chat { mut rig, a, chat } = showing_chat();
        type_words(&mut rig.rt, &chat, "One more thing");
        ask(&mut rig.rt);
        if by_list {
            // The list is read again for a change, and its pages lack the
            // session.
            a.script.set_rows(vec![]);
            a.notice(&json!({"version": 1, "changed": [ROW]}));
        } else {
            deleted_elsewhere(&a);
        }
        rig.until("the session gone", |rig| !is_listed(rig));
        rig.settle();
        assert_eq!(stage(&rig), None, "the sheet stayed open");
        keeps_the_page(&mut rig, &chat, true);
        assert_eq!(box_words(&rig, &chat).as_deref(), Some("One more thing"));
        assert!(sent(&a).is_empty());
        nothing_stored(&mut rig, &chat);
        assert_eq!(selection(&rig), None);
    }
}

/// The watch says the session is gone before this window's own receipt
/// comes: it went, but not as this window's delete, so the page stays with
/// the notice, and the late receipt changes nothing.
#[test]
fn a_watch_that_says_so_before_the_receipt_leaves_the_page() {
    let Chat { mut rig, a, chat } = showing_chat();
    let receipt = a.hold_next("session.delete");
    a.script.queue_reply(Archive::QuickSessions, "delete");
    ask(&mut rig.rt);
    confirm(&mut rig.rt);
    assert_eq!(stage(&rig), Some(Stage::Deleting));
    deleted_elsewhere(&a);
    rig.until("the session gone", |rig| !is_listed(rig));
    rig.settle();
    assert_eq!(stage(&rig), None);
    keeps_the_page(&mut rig, &chat, false);
    receipt.send(()).unwrap();
    rig.settle();
    keeps_the_page(&mut rig, &chat, false);
    assert_eq!(sent(&a).len(), 1);
    // Back leaves it for good.
    back(&mut rig.rt);
    back_on_the_page(&rig);
    nothing_stored(&mut rig, &chat);
}

/// The session goes while its actions, or its chat's detail panel, are open:
/// either closes with nothing picked and gives the keyboard to the chat, and
/// Back leaves the session as it does any other.
#[test]
fn a_menu_open_over_a_session_that_goes_closes() {
    for (opener, opens) in [(MORE, PANEL), ("chat-detail-open", "chat-detail-panel")] {
        let Chat { mut rig, a, chat } = showing_chat();
        click_key(&mut rig.rt, opener);
        assert!(element(&rig.rt, opens).is_some());
        deleted_elsewhere(&a);
        rig.until("the session gone", |rig| !is_listed(rig));
        rig.settle();
        assert!(element(&rig.rt, opens).is_none(), "{opener}'s menu stayed");
        keeps_the_page(&mut rig, &chat, false);
        assert_eq!(focused(&rig.rt), Some(sheet(&rig.rt)), "{opener}");
        back(&mut rig.rt);
        back_on_the_page(&rig);
        assert!(sent(&a).is_empty());
    }
}

/// A window whose Back steps hold a session that goes: Back passes over it,
/// unless the window wrote words there. Those come back with the notice,
/// under the session's name, though no copy of its messages was kept.
#[test]
fn back_reaches_a_deleted_session_only_for_words_kept_there() {
    for words in [false, true] {
        let Chat { mut rig, a, chat } = showing_chat();
        if words {
            type_words(&mut rig.rt, &chat, "Left there");
        }
        a.script.set_rows(vec![
            row_of("open-chat", A, "Studio", ROW),
            row_of("open-code-web", A, "Studio", "qs_other"),
        ]);
        a.notice(&json!({"version": 1, "changed": ["qs_other"]}));
        rig.until("both listed", |rig| rig.rows(1, A).len() == 2);
        queue_chat(&a, Runner::OpenCode, Archive::ChatV1);
        click_row(&mut rig.rt, A, "qs_other");
        let other = shown(&rig).expect("the other session");
        a.script
            .set_rows(vec![row_of("open-code-web", A, "Studio", "qs_other")]);
        a.notice(&json!({"version": 2, "deleted": [ROW]}));
        rig.until("the session gone", |rig| rig.rows(1, A) == ["qs_other"]);
        rig.settle();
        assert_eq!(shown(&rig), Some(other), "a deletion moved another page");
        back(&mut rig.rt);
        if words {
            assert_eq!(shown(&rig).as_ref(), Some(&chat));
            until_drawn(
                &mut rig,
                &format!("{} {}", quick_deleted::DELETED, quick_deleted::KEPT),
            );
            assert_eq!(box_words(&rig, &chat).as_deref(), Some("Left there"));
            let named = identity(&rig.rt);
            assert!(
                named.contains(" \u{b7} Studio \u{b7} /Projects/Example \u{b7} Chat"),
                "{named}"
            );
            assert!(!drawn_text(&rig.rt, "Reading the chat\u{2026}"));
            back(&mut rig.rt);
        }
        back_on_the_page(&rig);
    }
}

/// An older page of the list, read before the deletion and answered after
/// it, never brings the session back, nor its saved copy, and a late answer
/// to a read of its chat doesn't either.
#[test]
fn a_late_page_never_brings_a_deleted_session_back() {
    let Chat { mut rig, a, chat } = showing_chat();
    let late = a.hold_next("session.list");
    a.script.queue_page(rows_of(A, "Studio", &[ROW]));
    a.script.set_rows(vec![]);
    let asked = a.script.lists();
    a.notice(&json!({"version": 1, "changed": [ROW]}));
    rig.until("the older page asked for", |_| a.script.lists() > asked);
    a.notice(&json!({"version": 2, "deleted": [ROW]}));
    rig.until("the session gone", |rig| !is_listed(rig));
    late.send(()).unwrap();
    rig.settle();
    assert!(!is_listed(&rig), "an older page brought the session back");
    rig.rt.update({
        let chat = chat.clone();
        move |s, _| {
            let transcripts = &mut s.data.quick_sessions.chats.transcripts;
            assert!(
                transcripts.update(&chat, |_, _| ()).is_none(),
                "a late read changed a chat that is gone"
            );
        }
    });
    nothing_stored(&mut rig, &chat);
    keeps_the_page(&mut rig, &chat, false);
}

/// A lost link, or a list answered only in part, says nothing of a
/// deletion: the row, the chat and its saved copy stay, and no notice says
/// it was deleted.
#[test]
fn a_lost_link_or_a_partial_list_is_never_a_deletion() {
    let Chat { mut rig, a, chat } = showing_chat();
    ask(&mut rig.rt);
    // The next page can't be read whole: its one row is not a session.
    a.script
        .queue_page(json!({"result": {"sessions": [{"id": 7}]}}));
    let asked = a.script.lists();
    a.notice(&json!({"version": 1, "changed": ["another"]}));
    rig.until("the partial list read", |rig| {
        a.script.lists() > asked && rig.status(1, A) == Some(ScopeStatus::IncompleteOrFailed)
    });
    rig.settle();
    assert!(is_listed(&rig), "a partial list deleted the session");
    assert_eq!(stage(&rig), Some(Stage::Asking));

    rig.link("fa", None);
    rig.until("the computer out of reach", |rig| {
        rig.host().binding(&key(A)).is_none()
    });
    rig.settle();
    assert!(is_listed(&rig), "a lost link deleted the session");
    assert!(element(&rig.rt, NOTICE).is_none());
    assert!(copy_of(&rig, &chat).exists());
    assert_eq!(stage(&rig), Some(Stage::Asking));
    assert!(drawn_text(&rig.rt, "Studio can\u{2019}t be reached."));
    assert!(element(&rig.rt, CONFIRM).is_some_and(|button| button.disabled));
    press(&mut rig.rt, Key::Escape);
    assert!(
        element(&rig.rt, crate::chat::quick::ALERT).is_some(),
        "the page says its computer is away"
    );
    assert!(element(&rig.rt, MORE).is_some_and(|more| more.disabled));
    assert!(sent(&a).is_empty());
}

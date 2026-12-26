//! An automation's card with a connection when the app closes between its
//! vault's call and the answer, seen from a second app over the same folder
//! with the same approval key.

use alfonso_approval_key::CheckOutcome;
use alfonso_core::grant_approval::SlotPhase;

use super::super::flow_keys::{FILER, paired_with};
use super::automation::{
    RECORDED_MACHINE, VAULT, asked_once, body, both, calls, granted, open_card, phase, there, whole,
};
use super::lost::CHECK_AGAIN;
use super::served::{closes, idle, writes};
use super::signing::{Prompt, prompt};
use super::*;
use crate::approvals_under_way::folder::Folder;
use crate::source::approval_key::store::{Opener, Store};

/// An app that keeps its approvals in `folder`, paired with the computer that
/// filed the card. It opens the key store of the app before, if there was one.
fn started(folder: &Folder, store: Option<(Opener, String)>) -> (Window, Arc<Recorder>, Prompt) {
    let mut w = Window::new();
    if let Some((opener, approval)) = store {
        w.approval = approval;
        w.rt.update(|s, _| {
            s.data.approval_keys.store = Store::default();
            s.data.approval_keys.opener = opener;
            s.data.approval_keys.test_look();
        });
    }
    let starts = folder.starts();
    w.rt.update(|s, _| starts(s));
    let link = paired_with(&mut w, FILER, &[(FILER, RECORDED_MACHINE)]);
    link.reply(super::lost::GET, body(&whole()));
    open_card(&mut w, Some(FILER), &whole());
    let prompt = prompt(&mut w);
    let _ = crate::gate::take_authorized();
    (w, link, prompt)
}

#[test]
fn a_permission_under_way_goes_on_after_a_start_with_check_again_alone() {
    for after_the_yes in [false, true] {
        let folder = Folder::new(&format!("permission-{after_the_yes}"));
        let (mut w, link, prompt) = started(&folder, None);
        w.until("both answers", both);
        idle(&mut w);
        link.reply(VAULT, granted());
        link.hold_replies(if after_the_yes { ANSWER } else { VAULT });
        press(&mut w, "permission-answer-1");
        asked_once(&mut w, &prompt);
        prompt.answer(CheckOutcome::Approved);
        let reached = if after_the_yes { "granted" } else { "asked" };
        let last = if after_the_yes { ANSWER } else { VAULT };
        w.until("the call that hangs", |_| {
            writes(&link).last() == Some(&last.into())
        });
        assert_eq!(folder.stage().as_deref(), Some(reached));
        // What the disk holds now is what the next start finds.
        let held = folder.entries();
        let asked = calls(&link, VAULT);
        let answered = answers(&link);
        let store = (
            w.state().data.approval_keys.opener.clone(),
            w.approval.clone(),
        );
        drop(w);
        folder.plant(&held);

        let (mut w, link, prompt) = started(&folder, Some(store));
        w.until("Check again", |s| {
            drawn(s).is_some_and(|drawn| drawn.check_again.is_some())
        });
        idle(&mut w);
        assert_eq!(phase(&w), Some(SlotPhase::Unfinished), "{reached}");
        assert_eq!(status(&w).as_deref(), Some(Status::Unconfirmed.words()));
        for row in ["permission-answer-1", "permission-answer-2"] {
            assert!(rect_of(&w.rt, row).is_none(), "{reached}: {row}");
        }
        assert!(writes(&link).is_empty(), "nothing by itself");
        served::settle_gate(&mut w);
        link.reply(VAULT, granted());
        link.reply(ANSWER, there(&whole(), "install"));
        press(&mut w, CHECK_AGAIN);
        closes(&mut w, "the accepted answer closes the card");
        assert_eq!(writes(&link), [VAULT, ANSWER]);
        assert_eq!(calls(&link, VAULT), asked, "the same request");
        if after_the_yes {
            assert_eq!(answers(&link), answered, "the same signed answer");
        }
        assert_eq!(prompt.asked(), 0, "nobody is asked to sign again");
        assert_eq!(folder.stage(), None);
    }
}

/// An answer signed with another key, as one from another computer or person
/// would be, is not offered: the card is as any other.
#[test]
fn an_answer_signed_with_another_key_is_not_offered() {
    let folder = Folder::new("permission-foreign");
    let (mut w, link, prompt) = started(&folder, None);
    w.until("both answers", both);
    idle(&mut w);
    link.reply(VAULT, granted());
    link.hold_replies(ANSWER);
    press(&mut w, "permission-answer-1");
    asked_once(&mut w, &prompt);
    prompt.answer(CheckOutcome::Approved);
    w.until("the answer goes", |_| writes(&link) == [VAULT, ANSWER]);
    let held = folder.entries();
    drop(w);
    folder.plant(&held);

    let (mut w, link, _prompt) = started(&folder, None);
    w.until("both answers", both);
    idle(&mut w);
    assert!(drawn(w.state()).unwrap().check_again.is_none());
    assert!(matches!(phase(&w), None | Some(SlotPhase::Free)));
    assert!(writes(&link).is_empty());
    assert_eq!(folder.stage().as_deref(), Some("granted"), "it waits");
}

/// The list arrives before this computer's key was looked up: the signature
/// can't be checked yet, and meanwhile neither answer can be pressed.
#[test]
fn neither_answer_stands_while_the_key_is_still_looked_up() {
    let folder = Folder::new("permission-key");
    let (mut w, link, prompt) = started(&folder, None);
    w.until("both answers", both);
    idle(&mut w);
    link.reply(VAULT, granted());
    link.hold_replies(ANSWER);
    press(&mut w, "permission-answer-1");
    asked_once(&mut w, &prompt);
    prompt.answer(CheckOutcome::Approved);
    w.until("the answer goes", |_| writes(&link) == [VAULT, ANSWER]);
    let held = folder.entries();
    let store = (
        w.state().data.approval_keys.opener.clone(),
        w.approval.clone(),
    );
    drop(w);
    folder.plant(&held);

    let mut w = Window::new();
    w.approval = store.1;
    w.rt.update(|s, _| {
        s.data.approval_keys.store = Store::default();
        s.data.approval_keys.opener = store.0;
        s.data.approval_keys.test_look();
    });
    let starts = folder.starts();
    w.rt.update(|s, _| starts(s));
    let link = paired_with(&mut w, FILER, &[(FILER, RECORDED_MACHINE)]);
    // The computer's word about this computer's key is still on its way.
    link.hold_replies(PAIRED);
    open_card(&mut w, Some(FILER), &whole());
    for _ in 0..5 {
        w.rt.frame(0.);
        let drawn = drawn(w.state());
        assert!(
            drawn.is_none_or(|d| d.allow.is_none() && d.decline.is_none()),
            "an answer stands before the key is known"
        );
    }
    link.release_replies(PAIRED);
    w.until("Check again", |s| {
        drawn(s).is_some_and(|drawn| drawn.check_again.is_some())
    });
}

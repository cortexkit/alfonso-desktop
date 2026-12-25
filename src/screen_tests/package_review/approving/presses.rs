//! What a press on Approve can approve: nothing held across a change of
//! the selected release, nothing drawn for a review that has since been
//! approved or gone out of date, nothing from a window that stopped being
//! active or a key held down, and exactly one approval from a fresh
//! opening, its prepare and a new press. Escape closes the review before
//! the press without a write, and after it only dismisses it.

use alfonso_core::panes::catalog::review::words;
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode};
use serde_json::json;

use super::*;
use crate::panes::catalog::review::{CANCEL, INSTALL};
use crate::screen_tests::{click, rect_of};

/// Return held down on the control that has the keyboard: the key's
/// repeat, which presses nothing.
fn repeat_return(rt: &mut Runtime<App>) {
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::Enter,
            mods: Mods::default(),
            text: None,
            consumed_mods: Mods::default(),
            pressed: true,
            repeat: true,
        },
        enter,
        None,
    );
    settle(rt, 3);
}

/// Gives Approve the keyboard.
fn focus_approve(rt: &mut Runtime<App>) {
    rt.update(|_, tx| crate::ui::focus(tx, INSTALL));
    until(rt, "Approve has the keyboard", |rt| {
        super::super::focused(rt).is_some_and(|(key, _)| key.as_deref() == Some(INSTALL))
    });
}

/// The button goes down on Approve, the release selected here moves on to
/// a later version while it is held, and the button comes up: the review
/// ends out of date, still headed as before the press, and nothing is
/// approved or let through the input gate.
#[test]
fn a_click_held_while_the_selection_changes_approves_nothing() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    ready_review(&mut rt, FLOW, false);
    let (_, _, reads) = here.counts();
    crate::gate::take_authorized();
    let at = rect_of(&rt, INSTALL).expect("Approve is drawn");
    let (x, y) = (at[0] + at[2] / 2., at[1] + at[3] / 2.);
    rt.frame(1.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    let mut later = transition(FLOW_ONLY);
    row_of(&mut later, FLOW)["version"] = json!("2.0.0");
    here.set(later);
    notice(&mut rt);
    until(&mut rt, "the review out of date", |rt| {
        shows(rt, words::APPROVAL_CHANGED)
    });
    assert!(shows(&rt, &words::approval_heading("Studio", false)));
    assert_eq!(approve(&rt), None, "Approve is still offered");
    rt.pointer_up(x, y);
    settle(&mut rt, 5);
    assert_eq!(here.counts(), (1, 0, reads + 1));
    assert!(crate::gate::take_authorized().is_empty());
    assert!(attempt_key(&rt).is_none());
}

/// The installed flow stops needing approval, then needs it again on the next read:
/// the review ends out of date, and the press it drew approves nothing,
/// by its own frame, a click or Return. Only a fresh opening, its own
/// prepare and a new press approve, once, under a new key; a second press
/// on either old review after the approval approves nothing more.
#[test]
fn an_old_review_approves_nothing_after_a_change_and_back_or_after_its_approval() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    ready_review(&mut rt, FLOW, false);
    rt.frame(1.);
    let first = drawn(&rt);
    let (_, _, reads) = here.counts();
    here.set(transition(NEITHER));
    notice(&mut rt);
    until(&mut rt, "the cleared mark read", |_| {
        here.count(Op::CatalogInstalled) == reads + 1
    });
    settle(&mut rt, 3);
    here.set(transition(FLOW_ONLY));
    notice(&mut rt);
    until(&mut rt, "the mark read again", |_| {
        here.count(Op::CatalogInstalled) == reads + 2
    });
    until(&mut rt, "the review out of date", |rt| {
        shows(rt, words::APPROVAL_CHANGED)
    });
    settle(&mut rt, 5);
    assert_eq!(approve(&rt), None, "an out-of-date review offers Approve");
    press_every_way(&mut rt, &first);
    assert_eq!(here.counts(), (1, 0, reads + 2));

    press(&mut rt, CANCEL);
    until(&mut rt, "the review closed", |rt| !reviewing(rt));
    ready_review(&mut rt, FLOW, false);
    assert_eq!(here.count(Op::CatalogReviewPrepare), 2);
    rt.frame(1.);
    let second = drawn(&rt);
    here.queue(Op::CatalogReviewApply, approved());
    press(&mut rt, INSTALL);
    until(&mut rt, "the receipt", |rt| {
        shows(rt, "Approved @example/flow-board-tidy 1.0.0 for Studio.")
    });
    let key = attempt_key(&rt).expect("the receipt's approval");
    // Only the request key comes from this press. Compare every other
    // field with the recorded request to approve this flow.
    let apply = exchange("apply-dependency-only");
    let recorded: serde_json::Value =
        serde_json::from_str(apply["request_bytes"].as_str().unwrap()).unwrap();
    let mut expected = recorded["params"].clone();
    expected["request_key"] = json!(key);
    assert_eq!(here.sent(Op::CatalogReviewApply), [expected]);
    settle(&mut rt, 3);
    press_every_way(&mut rt, &first);
    press_every_way(&mut rt, &second);
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
    assert_eq!(here.count(Op::CatalogReviewPrepare), 2);
    assert_eq!(here.count(Op::CatalogReviewStatus), 0);
}

/// Escape before the press closes the review with no write. With the
/// window no longer active, neither a click nor Return approves, nor a
/// click as soon as it is active again, before the input gate's wait is
/// over; a held Return's repeat approves nothing; Return on Approve
/// approves once.
/// Escape after the press only dismisses the review: the approval, whose
/// answer was lost, stays unresolved, and nothing is read or sent again.
#[test]
fn escape_focus_loss_and_a_held_key_approve_nothing_and_return_approves_once() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    ready_review(&mut rt, FLOW, false);
    focus_surface(&mut rt);
    super::super::key(&mut rt, Key::Escape);
    until(&mut rt, "the review closed", |rt| !reviewing(rt));
    assert_eq!(here.counts().1, 0);
    assert!(
        rt.state
            .data
            .cloud_catalog
            .reviews
            .attempts
            .unresolved_approvals()
            .next()
            .is_none()
    );

    ready_review(&mut rt, FLOW, false);
    crate::gate::take_authorized();
    // The window stops being active. A test's settled gate ignores focus
    // changes, so it is unsettled first, as a real window's gate starts.
    rt.update(|s, tx| {
        s.windows.first_mut().gate.unsettle();
        crate::gate::focus(s, false, tx);
    });
    let at = rect_of(&rt, INSTALL).expect("Approve is drawn");
    rt.frame(1.);
    click(&mut rt, at);
    settle(&mut rt, 3);
    return_on_dialog(&mut rt);
    assert_eq!(here.counts().1, 0, "an inactive window approved");
    assert!(crate::gate::take_authorized().is_empty());
    assert!(reviewing(&rt));

    // Active again: a press still waits out the gate's dwell, then counts.
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
    let at = rect_of(&rt, INSTALL).expect("Approve is drawn");
    click(&mut rt, at);
    settle(&mut rt, 3);
    assert_eq!(here.counts().1, 0, "a press within the dwell approved");
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    until(&mut rt, "Approve ready again", |rt| {
        approve(rt) == Some(true)
    });
    focus_approve(&mut rt);
    rt.frame(1.);
    repeat_return(&mut rt);
    assert_eq!(here.counts().1, 0, "a key's repeat approved");

    here.queue(Op::CatalogReviewApply, lost());
    rt.frame(1.);
    super::super::key(&mut rt, Key::Enter);
    until(&mut rt, "the approval's answer lost", |rt| {
        shows(rt, &lost_words("Studio"))
    });
    assert_eq!(here.counts().1, 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    let key = attempt_key(&rt).expect("the approval sent");
    assert!(shows(&rt, &words::approval_heading("Studio", true)));
    focus_surface(&mut rt);
    super::super::key(&mut rt, Key::Escape);
    until(&mut rt, "the review dismissed", |rt| !reviewing(rt));
    settle(&mut rt, 5);
    assert!(
        rt.state
            .data
            .cloud_catalog
            .reviews
            .attempts
            .get(&key)
            .is_some_and(|attempt| attempt.state.unresolved()),
        "dismissing ended the approval"
    );
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
    assert_eq!(here.count(Op::CatalogReviewStatus), 0);
    assert_eq!(here.count(Op::CatalogReviewPrepare), 2);
}

/// A window a script drives reaches no confirmation: Approve, Return on
/// the dialog and on Approve each approve nothing and let nothing through
/// the input gate.
#[test]
fn a_window_a_script_drives_approves_nothing() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    ready_review(&mut rt, FLOW, false);
    crate::gate::take_authorized();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let at = rect_of(&rt, INSTALL).expect("Approve is drawn");
    rt.frame(1.);
    click(&mut rt, at);
    settle(&mut rt, 3);
    return_on_dialog(&mut rt);
    if approve(&rt).is_some() {
        focus_approve(&mut rt);
        rt.frame(1.);
        super::super::key(&mut rt, Key::Enter);
    }
    settle(&mut rt, 5);
    assert_eq!(here.counts().1, 0);
    assert!(crate::gate::take_authorized().is_empty());
    assert!(attempt_key(&rt).is_none());
}

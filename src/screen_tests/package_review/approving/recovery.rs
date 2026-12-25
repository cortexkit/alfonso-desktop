//! An approval whose outcome isn't known yet: a reconnect while it or its
//! status read is out, an answer that arrives after the connection it was
//! sent over is gone, a reconnect that reaches another computer, a status
//! read that never went out, and an approval closed and found again from
//! Catalog's line after its release left the list. The app never sends an
//! approval or a status read again by itself, and the approval's outcome is
//! read only by its own key, on the computer it went to.

use alfonso_core::panes::catalog::review::words;
use alfonso_core::wire::Op;
use subc_client_rs::CallError;

use super::*;
use crate::panes::catalog::review::{ACT, CANCEL, INSTALL};
use crate::source::catalog_reads::{approval_progress, hold_approval_open};

/// The receipt of the flow's approval on Studio.
const RECEIPT: &str = "Approved @example/flow-board-tidy 1.0.0 for Studio.";

/// A reconnect during the open, before handoff, is known not to have
/// sent anything. Only a fresh review is offered, not a status read.
#[test]
fn a_reconnect_during_open_leaves_the_approval_unsent() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    ready_review(&mut rt, FLOW, false);
    let opening = hold_approval_open(&rt.state);
    press(&mut rt, INSTALL);
    until(&mut rt, "the approval route opening after prepare", |rt| {
        approval_progress(&rt.state) == (2, 1) && shows(rt, &words::approval_sent("Studio"))
    });
    assert_eq!(here.count(Op::CatalogReviewApply), 0);
    disconnect(&mut rt);
    reconnect(&mut rt, 2);
    opening.send(()).unwrap();
    until(&mut rt, "the cancelled open", |rt| {
        approval_progress(&rt.state) == (2, 2)
    });
    settle(&mut rt, 10);
    assert!(shows(&rt, words::APPROVAL_NOT_SENT));
    assert_eq!(
        super::super::words_of(&rt, ACT).as_deref(),
        Some(words::REVIEW_AGAIN)
    );
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);
    assert_eq!(here.count(Op::CatalogReviewApply), 0);
    assert_eq!(here.count(Op::CatalogReviewStatus), 0);
}

/// The connection drops while the approval is out, and comes back to the
/// same computer. The approval's own answer, held until then, is dropped:
/// the approval reads as not confirmed, never as saved, and nothing is
/// sent again. Check status reads its outcome once, under its own key.
#[test]
fn a_reconnect_while_the_approval_is_out_drops_its_late_answer_and_resends_nothing() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    ready_review(&mut rt, FLOW, false);
    let release = here.hold(Op::CatalogReviewApply);
    here.queue(Op::CatalogReviewApply, approved());
    press(&mut rt, INSTALL);
    until(&mut rt, "the approval out", |rt| {
        here.count(Op::CatalogReviewApply) == 1 && shows(rt, &words::approval_sent("Studio"))
    });
    let key = attempt_key(&rt).expect("the approval sent");
    disconnect(&mut rt);
    reconnect(&mut rt, 2);
    release.send(()).unwrap();
    until(&mut rt, "the late approval reply after prepare", |rt| {
        approval_progress(&rt.state) == (2, 2)
    });
    until(&mut rt, "the approval not confirmed", |rt| {
        shows(rt, &lost_words("Studio"))
    });
    settle(&mut rt, 10);
    assert!(!shows(&rt, RECEIPT), "the late answer was taken");
    assert!(check_status_shown(&rt));
    assert_eq!(
        super::super::words_of(&rt, ACT).as_deref(),
        Some(words::CHECK_STATUS)
    );
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
    assert_eq!(here.count(Op::CatalogReviewStatus), 0);

    here.queue(Op::CatalogReviewStatus, status_applied());
    press(&mut rt, ACT);
    until(&mut rt, "the receipt", |rt| shows(rt, RECEIPT));
    assert_eq!(here.status_keys(), [key]);
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);
}

/// The connection drops while Check status is out, and comes back to the
/// same computer. The status read's own answer, held until then, is
/// dropped and nothing is read again on its own; the next Check status
/// reads once more under the same key.
#[test]
fn a_reconnect_while_check_status_is_out_drops_its_late_answer_and_resends_nothing() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    approve_flow(&mut rt, &here, lost(), &lost_words("Studio"));
    let key = attempt_key(&rt).expect("the approval sent");
    let release = here.hold(Op::CatalogReviewStatus);
    here.queue(Op::CatalogReviewStatus, status_applied());
    press(&mut rt, ACT);
    until(&mut rt, "the status read out", |rt| {
        here.count(Op::CatalogReviewStatus) == 1 && shows(rt, &words::approval_checking("Studio"))
    });
    disconnect(&mut rt);
    reconnect(&mut rt, 2);
    release.send(()).unwrap();
    until(
        &mut rt,
        "the late status reply after prepare and approval",
        |rt| approval_progress(&rt.state) == (3, 3),
    );
    until(&mut rt, "the approval not confirmed again", |rt| {
        shows(rt, &lost_words("Studio")) && check_status_shown(rt)
    });
    settle(&mut rt, 10);
    assert!(!shows(&rt, RECEIPT), "the late status was taken");
    assert_eq!(here.status_keys(), std::slice::from_ref(&key));
    assert_eq!(here.count(Op::CatalogReviewApply), 1);

    here.queue(Op::CatalogReviewStatus, status_applied());
    press(&mut rt, ACT);
    until(&mut rt, "the receipt", |rt| shows(rt, RECEIPT));
    assert_eq!(here.status_keys(), [key.clone(), key]);
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);
}

/// A reconnect reaches another computer that holds the same package: the
/// approval can't be checked there, so the dialog says to reconnect to
/// Studio and offers Close alone, and nothing is read or sent. Back on
/// Studio, proven by the directory, Check status reads it by its own key.
#[test]
fn a_reconnect_to_another_computer_reads_no_status_and_resends_nothing() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    approve_flow(&mut rt, &here, lost(), &lost_words("Studio"));
    let key = attempt_key(&rt).expect("the approval sent");
    disconnect(&mut rt);
    here.name(Computer {
        machine: OTHER,
        name: Some("Workbench"),
    });
    reconnect(&mut rt, 2);
    let elsewhere = words::approval_status_aside("Studio", false);
    until(&mut rt, "the reconnect words", |rt| {
        shows(rt, &words::approval_unconfirmed("Studio")) && shows(rt, &elsewhere)
    });
    assert!(!check_status_shown(&rt), "Check status on another computer");
    assert_eq!(
        super::super::words_of(&rt, CANCEL).as_deref(),
        Some(words::CLOSE)
    );
    return_on_dialog(&mut rt);
    settle(&mut rt, 10);
    assert_eq!(here.count(Op::CatalogReviewStatus), 0);
    assert_eq!(here.count(Op::CatalogReviewApply), 1);

    disconnect(&mut rt);
    here.name(Computer {
        machine: STUDIO,
        name: Some("Studio"),
    });
    reconnect(&mut rt, 3);
    until(&mut rt, "Check status back on Studio", check_status_shown);
    here.queue(Op::CatalogReviewStatus, status_applied());
    press(&mut rt, ACT);
    until(&mut rt, "the receipt", |rt| shows(rt, RECEIPT));
    assert_eq!(here.status_keys(), [key]);
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);
}

/// A status read that never went out says nothing of the approval: it
/// stays not confirmed with Check status, and the next Check status reads
/// under the same key. Nothing is approved again.
#[test]
fn a_status_read_that_never_went_out_leaves_the_approval_to_check_again() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    approve_flow(&mut rt, &here, lost(), &lost_words("Studio"));
    let key = attempt_key(&rt).expect("the approval sent");
    here.queue(
        Op::CatalogReviewStatus,
        Err(CallError::NotSent("the status read never left".into())),
    );
    press(&mut rt, ACT);
    until(&mut rt, "the status read tried", |_| {
        here.count(Op::CatalogReviewStatus) == 1
    });
    until(&mut rt, "Check status again", |rt| {
        shows(rt, &lost_words("Studio")) && check_status_shown(rt)
    });
    settle(&mut rt, 10);
    assert_eq!(here.count(Op::CatalogReviewStatus), 1);
    assert_eq!(here.count(Op::CatalogReviewApply), 1);

    here.queue(Op::CatalogReviewStatus, status_applied());
    press(&mut rt, ACT);
    until(&mut rt, "the receipt", |rt| shows(rt, RECEIPT));
    assert_eq!(here.status_keys(), [key.clone(), key]);
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);
}

/// The View status of the line over Catalog's list, the only line drawn.
fn view_status(rt: &Runtime<App>) -> String {
    let prefix = format!("catalog-{}-view-status-", pane_of(rt, Component::Catalog));
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .find(|key| key.starts_with(&prefix))
        .expect("the line's View status")
}

/// An approval closed with its answer lost keeps its line over Catalog's
/// list after its release leaves this computer's list. View status shows
/// it again with nothing prepared, read or sent, and Check status reads it
/// once by its own key on the computer it went to: no second prepare and
/// no second approval.
#[test]
fn a_closed_approval_whose_release_left_the_list_is_checked_by_its_own_key() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    approve_flow(&mut rt, &here, lost(), &lost_words("Studio"));
    let key = attempt_key(&rt).expect("the approval sent");
    press(&mut rt, CANCEL);
    until(&mut rt, "the review closed", |rt| !reviewing(rt));
    let line = "@example/flow-board-tidy 1.0.0 \u{b7} Approval on Studio";
    until(&mut rt, "the line over the list", |rt| shows(rt, line));

    let (_, _, reads) = here.counts();
    here.set(list(vec![installed(PERSONA, "persona", false, None)]));
    notice(&mut rt);
    until(&mut rt, "the list without the flow", |rt| {
        here.count(Op::CatalogInstalled) > reads
            && list_current(rt)
            && crate::panes::catalog::shown_local(&rt.state, crate::state::FIRST).is_empty()
    });
    settle(&mut rt, 3);
    assert!(shows(&rt, line), "the line left with the release");

    // By keyboard: with the flow's row gone the list may stand scrolled, so
    // the line can be out of the pointer's reach while it is still drawn.
    let button = view_status(&rt);
    let focus = button.clone();
    rt.update(move |_, tx| crate::ui::focus(tx, &focus));
    until(&mut rt, "View status has the keyboard", |rt| {
        super::super::focused(rt).is_some_and(|(key, _)| key.as_deref() == Some(button.as_str()))
    });
    rt.frame(1.);
    super::super::key(&mut rt, rune::Key::Enter);
    until(&mut rt, "the approval shown again", |rt| {
        attempt_key(rt).as_deref() == Some(key.as_str())
    });
    settle(&mut rt, 5);
    assert!(shows(&rt, &lost_words("Studio")));
    assert!(check_status_shown(&rt));
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);
    assert_eq!(here.count(Op::CatalogReviewStatus), 0);
    assert_eq!(here.count(Op::CatalogReviewApply), 1);

    here.queue(Op::CatalogReviewStatus, status_applied());
    press(&mut rt, ACT);
    until(&mut rt, "the receipt", |rt| shows(rt, RECEIPT));
    assert_eq!(here.status_keys(), [key]);
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
    press(&mut rt, CANCEL);
    until(&mut rt, "the receipt closed", |rt| !reviewing(rt));
    until(&mut rt, "the line gone", |rt| !shows(rt, line));
}

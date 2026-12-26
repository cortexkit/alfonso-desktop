//! Each refusal of an approval here in its own exact words, under the
//! heading of the stage it ends: before the press for a refused review,
//! after it for a refused approval. None is ever sent again on its own.
//! An expiry reported by a read or an approval cancels any pending press
//! on that review. "No approval needed" reads what's installed again
//! and never claims the approval was saved.

use alfonso_core::panes::catalog::review::{EXPIRED, words};
use alfonso_core::wire::Op;
use serde_json::json;

use super::*;
use crate::panes::catalog::review::{ACT, CANCEL, INSTALL};

/// A refusal case: its name, the answer, and the words it must show.
type Case = (&'static str, fn() -> Answer, &'static str);

/// A refused review's case: as [`Case`], with how many more reads of
/// what's installed it makes.
type ReviewCase = (&'static str, fn() -> Answer, &'static str, usize);

/// Every refusal of the approval itself: its exact words under "Approval
/// on Studio", with Close alone (Review again for an expired review), no
/// Check status and no Approve. One approval in all; a press drawn before
/// sends nothing more. "No approval needed" reads what's installed once
/// more and says nothing was approved.
#[test]
fn each_refused_approval_shows_its_own_words_and_sends_nothing_again() {
    let cases: [Case; 8] = [
        (
            "local only",
            || {
                refused(
                    "caller_forbidden",
                    json!({"reason": "approve_here_local_only"}),
                )
            },
            "Open Alfonso Desktop on Studio to approve this version.",
        ),
        (
            "forbidden",
            || answer("unpaired-apply"),
            "You can\u{2019}t approve this version here.",
        ),
        (
            "declined",
            || refused("operator_declined", json!({})),
            "Verifying it\u{2019}s you didn\u{2019}t complete on Studio.",
        ),
        (
            "no one to confirm",
            || refused("operator_presence_unavailable", json!({})),
            "Studio couldn\u{2019}t ask you to verify it\u{2019}s you.",
        ),
        (
            "invalid",
            || refused("invalid_params", json!({})),
            "This version couldn\u{2019}t be approved.",
        ),
        (
            "changed",
            || answer("selection-changed-during-prompt"),
            words::APPROVAL_CHANGED,
        ),
        (
            "not needed",
            || {
                refused(
                    "approval_not_needed",
                    json!({"name": FLOW, "version": "1.0.0"}),
                )
            },
            "This version no longer needs approval on Studio.",
        ),
        (
            "expired",
            || super::super::recorded(scenes::REFUSALS, "apply-expired"),
            EXPIRED,
        ),
    ];
    let mut problems = Vec::new();
    for (case, answer, expected) in cases {
        let here = Here::new(transition(FLOW_ONLY));
        let mut rt = window(SIZE, &here, Vec::new());
        ready_review(&mut rt, FLOW, false);
        rt.frame(1.);
        let before = drawn(&rt);
        let (_, _, reads) = here.counts();
        here.queue(Op::CatalogReviewApply, answer());
        press(&mut rt, INSTALL);
        until(&mut rt, expected, |rt| shows(rt, expected));
        settle(&mut rt, 10);
        let mut check = |holds: bool, why: String| {
            if !holds {
                problems.push(format!("{case}: {why}"));
            }
        };
        check(
            shows(&rt, &words::approval_heading("Studio", true)),
            "not headed as after the press".into(),
        );
        check(approve(&rt).is_none(), "Approve is offered".into());
        let act = super::super::words_of(&rt, ACT);
        let wanted_act = (case == "expired").then(|| words::REVIEW_AGAIN.to_owned());
        check(act == wanted_act, format!("its action is {act:?}"));
        check(
            super::super::words_of(&rt, CANCEL).as_deref() == Some(words::CLOSE),
            "no Close".into(),
        );
        check(
            !super::super::lines(&rt)
                .iter()
                .any(|line| line.starts_with("Approved ")),
            "it claims the approval was saved".into(),
        );
        let more_reads = usize::from(case == "not needed");
        check(
            here.counts() == (1, 1, reads + more_reads),
            format!(
                "sent {:?}, expected {:?}",
                here.counts(),
                (1, 1, reads + more_reads)
            ),
        );
        check(
            here.count(Op::CatalogReviewStatus) == 0,
            "it read a status".into(),
        );
        press_every_way(&mut rt, &before);
        check(
            here.count(Op::CatalogReviewApply) == 1,
            "it was approved again".into(),
        );
    }
    assert!(
        problems.is_empty(),
        "{} refusals went otherwise:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// A refused review of approving here, before any press: an older service
/// that doesn't offer local approvals (whichever of the two ways it says
/// so) and a release that no longer needs approval each end the review in
/// their own words under "Review for Studio", with Close alone.
/// Nothing is approved; "no approval needed" reads what's installed again.
#[test]
fn each_refused_review_shows_its_own_words_and_approves_nothing() {
    let cases: [ReviewCase; 3] = [
        (
            "unknown method",
            || refused("unknown_method", json!({})),
            words::APPROVAL_UNSUPPORTED,
            0,
        ),
        (
            "invalid params",
            || refused("invalid_params", json!({})),
            words::APPROVAL_UNSUPPORTED,
            0,
        ),
        (
            "not needed",
            || {
                refused(
                    "approval_not_needed",
                    json!({"name": FLOW, "version": "1.0.0"}),
                )
            },
            "This version no longer needs approval on Studio.",
            1,
        ),
    ];
    for (case, answer, expected, more_reads) in cases {
        let here = Here::new(transition(FLOW_ONLY));
        let mut rt = window(SIZE, &here, Vec::new());
        let (_, _, reads) = here.counts();
        here.queue(Op::CatalogReviewPrepare, answer());
        open_here(&mut rt, FLOW, false);
        until(&mut rt, expected, |rt| shows(rt, expected));
        settle(&mut rt, 10);
        assert!(
            shows(&rt, &words::approval_heading("Studio", false)),
            "{case}"
        );
        assert_eq!(approve(&rt), None, "{case}");
        assert_eq!(
            super::super::words_of(&rt, CANCEL).as_deref(),
            Some(words::CLOSE),
            "{case}"
        );
        assert_eq!(super::super::words_of(&rt, ACT), None, "{case}");
        return_on_dialog(&mut rt);
        assert_eq!(here.counts(), (1, 0, reads + more_reads), "{case}");
    }
}

/// A read of the review that the service answers as expired, here the
/// flow's source, retires the review: Approve is withdrawn, no press sends
/// anything, and nothing is read again on its own. Review again prepares a
/// fresh review, still approving nothing.
#[test]
fn an_expired_read_retires_the_review_and_sends_nothing_again() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    ready_review(&mut rt, FLOW, false);
    rt.frame(1.);
    let before = drawn(&rt);
    here.queue(
        Op::CatalogReviewSource,
        refused("review_expired", json!({})),
    );
    press(&mut rt, "catalog-review-source");
    until(&mut rt, "the review expired", |rt| shows(rt, EXPIRED));
    settle(&mut rt, 10);
    assert_eq!(approve(&rt), None);
    assert_eq!(
        super::super::words_of(&rt, ACT).as_deref(),
        Some(words::REVIEW_AGAIN)
    );
    press_every_way(&mut rt, &before);
    assert_eq!(here.count(Op::CatalogReviewApply), 0);
    assert_eq!(here.count(Op::CatalogReviewSource), 1);
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);

    press(&mut rt, ACT);
    until(&mut rt, "a fresh review prepared", |_| {
        here.count(Op::CatalogReviewPrepare) == 2
    });
    settle(&mut rt, 5);
    assert_eq!(here.count(Op::CatalogReviewApply), 0);
}

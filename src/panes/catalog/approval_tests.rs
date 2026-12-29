//! Approving a release on this computer from Catalog, in a window: what the
//! review dialog says, what one press sends, what happens when Fonsos and
//! Projects pauses or restarts, the Catalog's line for an approval whose
//! outcome isn't known, and the review an approval still pending holds.
//! Every request reaches a stand-in for this computer's Fonsos and Projects
//! that answers as recorded, and is counted.

use std::sync::Arc;

use alfonso_core::panes::catalog::review::Act;
use alfonso_core::wire::Op;
use rune::Runtime;
use serde_json::Value;
use subc_client_rs::CallError;

use super::tests::{
    FLOW, Here, Host, PERSONA, SECOND, STUDIO, approval_window, approve_button, approve_record,
    installed_list, installed_row, list_pane, local_key, pane_count, press, public, reviewing,
    side_names, transition, until, until_enabled,
};
use super::*;
use crate::screen_tests::{rect_of, settle, top_of, window_of};
use crate::source::catalog_reads::{publish_approval_pin_for_test, suspend_approval_pin_for_test};

/// How the stand-in answers an approval and a status read.
type Answer = fn() -> Result<Vec<u8>, CallError>;

fn recorded(case: &str) -> Vec<u8> {
    approve_record(case)["reply_bytes"]
        .as_str()
        .unwrap()
        .as_bytes()
        .to_vec()
}

/// The approval was saved, as recorded.
fn approved() -> Result<Vec<u8>, CallError> {
    Ok(recorded("apply-dependency-only"))
}

/// The request went out and its answer was lost.
fn lost() -> Result<Vec<u8>, CallError> {
    Err(CallError::OutcomeUnknown(
        std::io::Error::other("reply lost").into(),
    ))
}

/// The status read says the approval was saved.
fn status_applied() -> Result<Vec<u8>, CallError> {
    Ok(br#"{"result":{"state":"applied","generation":9}}"#.to_vec())
}

/// Makes `here` answer in the window: its installed list, the recorded
/// review of the flow (or of the persona that requires it), and `apply`
/// and `status` for the approval and its status read.
fn answering(rt: &mut Runtime<App>, here: &Here, apply: Answer, status: Answer) {
    let (sent, installed) = (here.sent.clone(), here.installed.clone());
    rt.update(move |s, _| {
        Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
            sent.lock()
                .unwrap()
                .push((request.op(), request.params().clone()));
            match request.op() {
                Op::CatalogInstalled => {
                    Ok(serde_json::to_vec(&*installed.lock().unwrap()).unwrap())
                }
                Op::CatalogReviewPrepare
                    if request.params()["change"]["approve_here"]["name"] == PERSONA =>
                {
                    Ok(recorded("phone-prepare"))
                }
                Op::CatalogReviewPrepare => Ok(recorded("prepare-dependency-only")),
                Op::CatalogReviewApply => apply(),
                Op::CatalogReviewStatus => status(),
                Op::CatalogUsedBy => Ok(serde_json::to_vec(&serde_json::json!({
                    "result": {"package": request.params()["package"], "users": []}
                }))
                .unwrap()),
                _ => Err(CallError::Module(
                    serde_json::from_value(
                        serde_json::json!({"code": "unknown_method", "message": "not here"}),
                    )
                    .unwrap(),
                )),
            }
        }));
    });
}

/// Catalog with everything an approval here needs, this computer named
/// Studio, the flow marked on its own row, and its review open over the
/// window with Approve ready to press.
fn flow_review(here: &Here, apply: Answer, status: Answer) -> Runtime<App> {
    let host = Host::default();
    let mut rt = approval_window(&host, here, true);
    answering(&mut rt, here, apply, status);
    open_flow_review(&mut rt);
    rt
}

/// Picks the flow's own row and opens its review from the side, then
/// waits until Approve can be pressed. The row may stand out of sight
/// below the public packages, so it is picked as the arrows would.
fn open_flow_review(rt: &mut Runtime<App>) {
    until(rt, |rt| {
        shown_local(&rt.state, crate::state::FIRST)
            .iter()
            .any(|offer| offer.subject.package == FLOW)
    });
    rt.update(|s, _| {
        s.windows.first_mut().panes.catalog.pick = Some(Pick::LocalOnly {
            name: FLOW.into(),
            version: "1.0.0".into(),
        })
    });
    until(rt, |rt| side_names(rt, FLOW));
    until_enabled(rt, FLOW);
    let (button, _) = approve_button(rt, FLOW).unwrap();
    rt.frame(1.);
    press(rt, &button);
    until(rt, |rt| approve(rt) == Some(true));
}

/// Approve, and whether it can be pressed, while it is drawn.
fn approve(rt: &Runtime<App>) -> Option<bool> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(review::INSTALL))
        .map(|e| !e.disabled)
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

fn spoken(rt: &Runtime<App>, label: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.label.as_deref() == Some(label))
}

fn count(here: &Here, op: Op) -> usize {
    here.sent(op).len()
}

/// The review over the window, if one is.
fn opened_here(rt: &Runtime<App>) -> Option<&review::Opened> {
    review::opened(&rt.state, rt.state.windows.id_of(crate::state::FIRST))
}

/// The review over the window: its opening, and what its last frame drew.
fn drawn(rt: &Runtime<App>) -> (u64, alfonso_core::panes::catalog::review::Drawn) {
    let opened = opened_here(rt).expect("a review is open");
    (
        opened.opening_id(),
        opened.drawn.clone().expect("a frame was drawn"),
    )
}

/// Return on the dialog itself, which approves what the frame drew when
/// Approve can be pressed.
fn return_on_dialog(rt: &mut Runtime<App>) {
    rt.update(|_, tx| crate::ui::focus(tx, crate::dialog::SURFACE));
    rt.frame(0.);
    super::tests::key(rt, Key::Enter);
}

/// Every way to approve the frame drawn before: the press it carried,
/// a click on the button and Return.
fn press_every_way(
    rt: &mut Runtime<App>,
    before: &(u64, alfonso_core::panes::catalog::review::Drawn),
) {
    let (id, old) = before.clone();
    rt.update(move |s, tx| review::install_pressed(s, id, &old, tx));
    if let Some(at) = rect_of(rt, review::INSTALL) {
        crate::screen_tests::click(rt, at);
    }
    return_on_dialog(rt);
    settle(rt, 5);
}

fn attempt_key(rt: &Runtime<App>) -> Option<String> {
    opened_here(rt).and_then(|opened| opened.dialog.attempt_key().map(str::to_owned))
}

/// The dialog says whose approval it reviews, what it covers and on which
/// computer. One press sends one apply of exactly that review, without
/// selections, under one key, and nothing presses it again; the receipt
/// names what was approved.
#[test]
fn approve_on_studio_sends_one_apply_of_the_review_drawn() {
    let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
    let mut rt = flow_review(&here, approved, status_applied);
    assert!(shows(&rt, "Review for Studio"));
    assert!(shows(&rt, approval::ALREADY_SELECTED));
    assert!(spoken(&rt, "Needs approval on Studio"));
    assert!(!spoken(&rt, "No approval needed on Studio"));
    assert!(shows(&rt, "@example/flow-board-tidy \u{b7} Version 1.0.0"));
    assert!(shows(
        &rt,
        "Only version 1.0.0 of this automation will be approved for Studio."
    ));
    assert!(shows(&rt, "Details") && shows(&rt, "Source code"));
    assert!(spoken(&rt, "Approve for Studio"));
    assert!(shows(&rt, "Cancel"));
    assert_eq!(count(&here, Op::CatalogReviewPrepare), 1);
    assert_eq!(count(&here, Op::CatalogReviewApply), 0);

    rt.frame(1.);
    press(&mut rt, review::INSTALL);
    until(&mut rt, |_| count(&here, Op::CatalogReviewApply) == 1);
    until(&mut rt, |rt| {
        shows(rt, "Approved @example/flow-board-tidy 1.0.0 for Studio.")
    });
    assert!(shows(&rt, "Approval for Studio"));
    let applied = here.sent(Op::CatalogReviewApply);
    let recorded: Value = serde_json::from_str(
        approve_record("apply-dependency-only")["request_bytes"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let params = &applied[0];
    assert_eq!(params["review_id"], recorded["params"]["review_id"]);
    assert_eq!(params["review_digest"], recorded["params"]["review_digest"]);
    assert!(params.get("selections").is_none());
    let key = attempt_key(&rt).expect("the dialog shows the approval it sent");
    assert_eq!(params["request_key"], key.as_str());

    // Nothing presses it again: a held key, the button and Return.
    return_on_dialog(&mut rt);
    if let Some(at) = rect_of(&rt, review::INSTALL) {
        crate::screen_tests::click(&mut rt, at);
    }
    settle(&mut rt, 10);
    assert_eq!(count(&here, Op::CatalogReviewApply), 1);
    assert_eq!(count(&here, Op::CatalogReviewStatus), 0);
}

/// Only the inventory read after approval reports the flow as ready.
#[test]
fn a_saved_local_receipt_reads_its_computer_after_approval() {
    let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
    let mut rt = flow_review(&here, approved, status_applied);
    let before = count(&here, Op::CatalogInstalled);
    let mut active = installed_row(FLOW, "flow", false, None);
    active["here"] = serde_json::json!("active");
    *here.installed.lock().unwrap() = installed_list(vec![active]);
    rt.frame(1.);
    press(&mut rt, review::INSTALL);
    until(&mut rt, |rt| {
        shows(rt, "Approved @example/flow-board-tidy 1.0.0 for Studio.")
            && count(&here, Op::CatalogInstalled) > before
            && crate::source::catalog_reads::review_facts(&rt.state.data.cloud_catalog).1
    });
    settle(&mut rt, 3);
    assert_eq!(count(&here, Op::CatalogReviewApply), 1);
    assert_eq!(count(&here, Op::CatalogInstalled), before + 1);
    let row = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("catalog-review-computer-0"))
        .unwrap();
    assert_eq!(
        row.label.as_deref(),
        Some("Studio · This computer: Ready to use")
    );
    assert!(shows(&rt, "This version is ready."));
    assert!(rect_of(&rt, "catalog-review-computers").is_none());
    assert!(rect_of(&rt, "catalog-review-computer-1").is_none());
}

/// Keep the review but disable Approve while the connection cannot verify
/// which instance of Fonsos and Projects is running. If the same instance
/// returns, only a new press may approve.
#[test]
fn a_paused_pin_holds_approve_until_the_same_pin_returns() {
    let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
    let mut rt = flow_review(&here, approved, status_applied);
    rt.frame(1.);
    let before = drawn(&rt);
    assert!(before.1.tuple().is_some());
    rt.update(|s, _| suspend_approval_pin_for_test(s));
    until(&mut rt, |rt| approve(rt) == Some(false));
    // The checked review stays in sight.
    assert!(shows(&rt, "@example/flow-board-tidy \u{b7} Version 1.0.0"));
    press_every_way(&mut rt, &before);
    assert_eq!(count(&here, Op::CatalogReviewApply), 0);
    assert!(attempt_key(&rt).is_none());

    rt.update(|s, _| publish_approval_pin_for_test(s, 7));
    until(&mut rt, |rt| approve(rt) == Some(true));
    let (id, old) = before.clone();
    rt.update(move |s, tx| review::install_pressed(s, id, &old, tx));
    settle(&mut rt, 5);
    assert_eq!(count(&here, Op::CatalogReviewApply), 0);
    rt.frame(1.);
    press(&mut rt, review::INSTALL);
    until(&mut rt, |_| count(&here, Op::CatalogReviewApply) == 1);
    settle(&mut rt, 10);
    assert_eq!(count(&here, Op::CatalogReviewApply), 1);
}

/// A replacement instance of Fonsos and Projects invalidates the review.
/// Only Close remains, and no press sends an approval.
#[test]
fn a_replaced_pin_ends_the_review_unsent() {
    let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
    let mut rt = flow_review(&here, approved, status_applied);
    rt.frame(1.);
    let before = drawn(&rt);
    rt.update(|s, _| publish_approval_pin_for_test(s, 8));
    until(&mut rt, |rt| shows(rt, "This review is out of date."));
    assert!(shows(&rt, "Review for Studio"));
    assert!(approve(&rt).is_none());
    assert!(shows(&rt, "Close"));
    press_every_way(&mut rt, &before);
    assert_eq!(count(&here, Op::CatalogReviewApply), 0);
    assert_eq!(count(&here, Op::CatalogReviewPrepare), 1);
}

/// Opens the flow's review and approves it with its answer lost.
fn lost_approval(here: &Here) -> Runtime<App> {
    let mut rt = flow_review(here, lost, status_applied);
    rt.frame(1.);
    press(&mut rt, review::INSTALL);
    until(&mut rt, |rt| {
        shows(rt, "Studio hasn\u{2019}t confirmed the result.")
    });
    assert_eq!(count(here, Op::CatalogReviewApply), 1);
    rt
}

fn check_status_shown(rt: &Runtime<App>) -> bool {
    rect_of(rt, review::ACT).is_some()
}

/// After a lost reply, hide Check status until this connection can
/// verify the service again. A new press then reads the result once
/// by the original approval key.
#[test]
fn check_status_waits_for_the_same_pin_and_reads_once_by_the_original_key() {
    let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
    let mut rt = lost_approval(&here);
    let key = attempt_key(&rt).unwrap();
    assert!(check_status_shown(&rt));
    rt.update(|s, _| suspend_approval_pin_for_test(s));
    until(&mut rt, |rt| !check_status_shown(rt));
    let id = drawn(&rt).0;
    rt.update(move |s, tx| review::act_pressed(s, id, Act::CheckStatus, tx));
    settle(&mut rt, 5);
    assert_eq!(count(&here, Op::CatalogReviewStatus), 0);

    rt.update(|s, _| publish_approval_pin_for_test(s, 7));
    until(&mut rt, check_status_shown);
    rt.frame(1.);
    press(&mut rt, review::ACT);
    until(&mut rt, |rt| {
        shows(rt, "Approved @example/flow-board-tidy 1.0.0 for Studio.")
    });
    let status = here.sent(Op::CatalogReviewStatus);
    assert_eq!(status.len(), 1);
    assert_eq!(status[0]["request_key"], key.as_str());
    assert_eq!(count(&here, Op::CatalogReviewApply), 1);
    assert_eq!(count(&here, Op::CatalogReviewPrepare), 1);
}

/// After Fonsos and Projects is replaced, the directory still proves this
/// is the computer the approval went to, so Check status reads it once by
/// its original key through the new service. No repeat approval.
#[test]
fn check_status_after_a_replaced_pin_reads_the_proven_computer_once() {
    let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
    let mut rt = lost_approval(&here);
    let key = attempt_key(&rt).unwrap();
    rt.update(|s, _| publish_approval_pin_for_test(s, 8));
    settle(&mut rt, 5);
    until(&mut rt, check_status_shown);
    rt.frame(1.);
    press(&mut rt, review::ACT);
    until(&mut rt, |_| count(&here, Op::CatalogReviewStatus) == 1);
    settle(&mut rt, 10);
    let status = here.sent(Op::CatalogReviewStatus);
    assert_eq!(status.len(), 1);
    assert_eq!(status[0]["request_key"], key.as_str());
    assert_eq!(count(&here, Op::CatalogReviewApply), 1);
}

/// The line's key, as the list's slot names it.
fn status_slot(rt: &Runtime<App>, key: &str) -> String {
    let pane = list_pane(rt);
    format!("catalog-slot-{pane}-status-{:x}", status_id(key))
}

/// An approval whose outcome isn't known has a line above the list's
/// rows, whatever the chip and the words typed, never counted as a
/// package and never naming its key. View status shows it again with
/// nothing asked or sent; once its outcome is known the line goes.
#[test]
fn an_unknown_outcome_keeps_a_line_above_the_list_until_it_is_known() {
    let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
    let mut rt = lost_approval(&here);
    let key = attempt_key(&rt).unwrap();
    let words = "@example/flow-board-tidy 1.0.0 \u{b7} Approval on Studio";
    press(&mut rt, review::CANCEL);
    until(&mut rt, |rt| !reviewing(rt));
    until(&mut rt, |rt| shows(rt, words));
    let pane = list_pane(&rt);
    let flow = local_key(&rt, FLOW);
    let slot = status_slot(&rt, &key);
    let [_, line_y, ..] = rect_of(&rt, &slot).expect("the line is drawn");
    let first = shown_packages(&rt.state, crate::state::FIRST)[0]
        .name
        .clone();
    let first =
        rect_of(&rt, &row_key(pane, &Pick::Package(first))).expect("the first package is drawn");
    assert!(line_y < first[1]);
    if let Some(row) = rect_of(&rt, &flow) {
        assert!(line_y < row[1]);
    }
    assert!(spoken(&rt, words));
    assert!(spoken(&rt, approval::VIEW_STATUS));
    // Never a package: not counted, not stepped onto.
    let counted = pane_count(&rt);
    assert_eq!(
        counted,
        Some(
            (shown_packages(&rt.state, crate::state::FIRST).len()
                + shown_local(&rt.state, crate::state::FIRST).len())
            .to_string()
        )
    );
    // The key is never shown or spoken.
    assert!(rt.elements().iter().all(|e| {
        !e.text.as_deref().is_some_and(|text| text.contains(&key))
            && !e.label.as_deref().is_some_and(|label| label.contains(&key))
            && !e.key.as_deref().is_some_and(|name| name.contains(&key))
    }));
    // Through a chip and words that match nothing.
    press(&mut rt, &format!("catalog-{pane}-chip-Plugins"));
    rt.update(|s, _| s.windows.first_mut().panes.catalog.query = TextEdit::new("nothing-at-all"));
    settle(&mut rt, 3);
    until(&mut rt, |rt| {
        shows(rt, words) && rect_of(rt, &flow).is_none()
    });

    let (prepares, reads, applies) = (
        count(&here, Op::CatalogReviewPrepare),
        count(&here, Op::CatalogReviewStatus),
        count(&here, Op::CatalogReviewApply),
    );
    let button = format!("catalog-{pane}-view-status-{:x}", status_id(&key));
    rt.frame(1.);
    press(&mut rt, &button);
    until(&mut rt, |rt| {
        attempt_key(rt).as_deref() == Some(key.as_str())
    });
    assert!(shows(&rt, "Approval for Studio"));
    assert!(check_status_shown(&rt));
    settle(&mut rt, 10);
    assert_eq!(
        (
            count(&here, Op::CatalogReviewPrepare),
            count(&here, Op::CatalogReviewStatus),
            count(&here, Op::CatalogReviewApply),
        ),
        (prepares, reads, applies)
    );

    rt.frame(1.);
    press(&mut rt, review::ACT);
    until(&mut rt, |rt| {
        shows(rt, "Approved @example/flow-board-tidy 1.0.0 for Studio.")
    });
    // The dialog still shows the result; the line is gone.
    until(&mut rt, |rt| rect_of(rt, &slot).is_none());
    assert!(!shows(&rt, words));
}

/// With the flow's approval still pending, the review of a persona that
/// requires it says so with View status and Close, offers no Approve,
/// and Return sends nothing. View status shows the flow's approval in
/// its place with nothing asked or sent.
#[test]
fn a_pending_approval_holds_an_overlapping_review_with_view_status() {
    let host = Host::default();
    host.extra.lock().unwrap().extend([
        public(PERSONA, "persona", "1.0.0"),
        public(SECOND, "persona", "1.0.0"),
    ]);
    let here = Here::new(installed_list(vec![
        installed_row(PERSONA, "persona", false, None),
        installed_row(SECOND, "persona", false, None),
        installed_row(FLOW, "flow", true, Some(&[PERSONA, SECOND])),
    ]));
    let mut rt = approval_window(&host, &here, true);
    answering(&mut rt, &here, lost, status_applied);
    let flow = local_key(&rt, FLOW);
    // The extra personas push this row below the visible list on some
    // systems. A virtual row can have bounds before it can take a click.
    until(&mut rt, |rt| rect_of(rt, &flow).is_some());
    let list = super::list_key(list_pane(&rt));
    rt.update(|_, tx| tx.scroll_into_view_in(list.clone(), flow.clone()));
    until(&mut rt, |rt| {
        let Some([_, top, _, height]) = rect_of(rt, &list) else {
            return false;
        };
        rect_of(rt, &flow).is_some_and(|[_, y, _, h]| y >= top && y + h <= top + height)
    });
    press(&mut rt, &flow);
    until(&mut rt, |rt| side_names(rt, FLOW));
    until_enabled(&mut rt, FLOW);
    let (button, _) = approve_button(&rt, FLOW).unwrap();
    rt.frame(1.);
    press(&mut rt, &button);
    until(&mut rt, |rt| approve(rt) == Some(true));
    rt.frame(1.);
    press(&mut rt, review::INSTALL);
    until(&mut rt, |_| count(&here, Op::CatalogReviewApply) == 1);
    until(&mut rt, check_status_shown);
    let key = attempt_key(&rt).unwrap();
    press(&mut rt, review::CANCEL);
    until(&mut rt, |rt| !reviewing(rt));

    // The persona's row may be out of sight below the list's others.
    rt.update(|s, _| {
        s.windows.first_mut().panes.catalog.pick = Some(Pick::Package(PERSONA.into()))
    });
    until(&mut rt, |rt| side_names(rt, PERSONA));
    until_enabled(&mut rt, PERSONA);
    let (button, _) = approve_button(&rt, PERSONA).unwrap();
    rt.frame(1.);
    press(&mut rt, &button);
    let pending =
        "An earlier approval for @example/flow-board-tidy 1.0.0 is still pending on Studio.";
    until(&mut rt, |rt| shows(rt, pending));
    assert_eq!(count(&here, Op::CatalogReviewPrepare), 2);
    assert!(spoken(&rt, "No approval needed on Studio"));
    assert!(approve(&rt).is_none());
    assert!(shows(&rt, "Close"));
    assert!(rect_of(&rt, review::VIEW_STATUS).is_some());
    return_on_dialog(&mut rt);
    settle(&mut rt, 5);
    assert_eq!(count(&here, Op::CatalogReviewApply), 1);

    rt.frame(1.);
    press(&mut rt, review::VIEW_STATUS);
    until(&mut rt, |rt| {
        attempt_key(rt).as_deref() == Some(key.as_str())
    });
    settle(&mut rt, 10);
    assert_eq!(count(&here, Op::CatalogReviewPrepare), 2);
    assert_eq!(count(&here, Op::CatalogReviewApply), 1);
    assert_eq!(count(&here, Op::CatalogReviewStatus), 0);
}

/// How tall the drawn text `words` stands, if it is drawn.
fn height_of(rt: &Runtime<App>, words: &str) -> Option<f32> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(words))
        .map(|e| e.rect[3])
}

/// A computer name too long for one line takes two lines in the heading
/// and wraps in the captions and the note, never cut; Approve keeps the
/// whole name in what it speaks.
#[test]
fn a_long_computer_name_wraps_rather_than_being_cut() {
    const LONG: &str = "Studio workstation in the north-east corner of the second floor \
        office at the far end of the long corridor";
    let host = Host::default();
    let here = Here::new(transition("parent-approved-but-dependency-needs-approval"));
    let mut rt = window_of((1280., 800.));
    let (installing, serving) = (host.clone(), here.clone());
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        installing.install(s);
        serving.install(s);
        s.data.sign_ins_transport_epoch = Some(1);
        *s.live = Some(crate::source::Live::for_avatar_benchmark(Arc::new(|| {})));
        // The directory names this computer by the long name.
        Shown::quiet(&mut s.data.project_computers).calls = Some(Arc::new(|_| {
            Ok(serde_json::to_vec(&serde_json::json!({"result": {
                "generation": 1, "thisComputer": STUDIO, "projects": [],
                "workspaces": [{"workspaceId": "ws-studio",
                    "computers": [{"machine": STUDIO, "name": LONG}]}]
            }}))
            .unwrap())
        }));
        s.show_view_keyed(rules::TITLE);
    });
    settle(&mut rt, 2);
    rt.update(|s, _| crate::source::catalog_reads::approval_ready_for_test(s));
    answering(&mut rt, &here, approved, status_applied);
    open_flow_review(&mut rt);
    let heading = format!("Review for {LONG}");
    let one_line = 18.;
    assert!(height_of(&rt, &heading).is_some_and(|tall| tall > 1.5 * one_line));
    let caption = format!("Needs approval on {LONG}").to_uppercase();
    assert!(height_of(&rt, &caption).is_some_and(|tall| tall > 1.5 * 14.));
    let note = format!("Only version 1.0.0 of this automation will be approved for {LONG}.");
    assert!(height_of(&rt, &note).is_some_and(|tall| tall > 1.5 * one_line));
    assert!(spoken(&rt, &format!("Approve for {LONG}")));
}

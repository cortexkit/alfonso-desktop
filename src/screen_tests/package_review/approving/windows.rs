//! An approval here seen from two windows, and beside an update of the
//! same package: while one approval of a release is pending or lost,
//! neither another window nor another review that would approve the same
//! release sends anything, and its success frees every review that waited
//! on it but leaves an unrelated release as it was. An update and an
//! approval of the same package never take each other's place, and the
//! second to be pressed sends nothing, in either order.

use alfonso_core::panes::catalog::review::{Operation, words};
use alfonso_core::wire::Op;
use serde_json::json;

use super::*;
use crate::panes::catalog::review::{ACT, CANCEL, INSTALL, VIEW_STATUS};
use crate::screen_tests::window_draws::in_window;
use crate::state::WindowId;

/// The words a review gives while the approval of the subject named is
/// pending: the flow's own, or the persona's that marked the flow.
const PENDING_FLOW: &str =
    "An earlier approval for @example/flow-board-tidy 1.0.0 is still pending on Studio.";
const PENDING_PERSONA: &str =
    "An earlier approval for @example/persona-cto 1.0.0 is still pending on Studio.";

/// The second window's id.
fn id_of(rt: &Runtime<App>, key: &str) -> WindowId {
    rt.state.windows.id_of(Some(key))
}

/// The review open over the window `key`, if one is.
fn opened_in<'a>(rt: &'a Runtime<App>, key: &str) -> Option<&'a review::Opened> {
    review::opened(&rt.state, id_of(rt, key))
}

/// In the second window `key`, picks `pick`, the row of `name`, and
/// presses its side's "Review and approve here" once it can be pressed.
fn open_in(rt: &mut Runtime<App>, key: &str, name: &str, pick: Pick) {
    let other = key.to_owned();
    rt.with_window(key, move |b| {
        let id = id_of(b, &other);
        b.update(move |s, _| s.windows.get_mut(id).panes.catalog.pick = Some(pick));
        until(b, "the second window's side", |b| side_names(b, name));
        until(b, "an approval the second window can open", |b| {
            crate::panes::catalog::approval_enabled(&b.state, id)
        });
        let side = b
            .state
            .view_of(id)
            .root
            .panes()
            .into_iter()
            .find(|(_, kind)| *kind == Component::Package)
            .expect("the second window's side")
            .0;
        let button = crate::panes::catalog::approve_key(side, &release(name));
        until(b, "the second window's button", |b| {
            super::super::control(b, &button).is_some_and(|e| !e.disabled)
        });
        super::super::press(b, &button);
        until(b, "the second window's review", |b| {
            review::opened(&b.state, id).is_some()
        });
    })
    .expect("the second window is open");
}

/// The words the second window `key` draws, once settled.
fn lines_in(rt: &mut Runtime<App>, key: &str) -> Vec<String> {
    rt.with_window(key, |b| {
        settle(b, 3);
        super::super::lines(b)
    })
    .expect("the second window is open")
}

/// While the persona's approval in the first window is lost, the second
/// window's review of the other persona and its review of the flow itself
/// each say the persona's approval is pending, with View status and Close
/// and no Approve, and Return there sends nothing: one approval in all.
/// Its status, read under its own key, says it was saved: the receipt
/// names only the flow, the one release the review marked, and neither
/// persona offers an approval any more, while the skill still offers its
/// own.
#[test]
fn two_windows_send_one_approval_whose_success_frees_both_personas_but_not_the_skill() {
    let here = Here::new(list(vec![
        installed(PERSONA, "persona", false, None),
        installed(SECOND, "persona", false, None),
        installed(FLOW, "flow", true, Some(&[PERSONA, SECOND])),
        installed(SKILL, "skill", true, None),
    ]));
    let listed = vec![
        public(PERSONA, "persona", "1.0.0"),
        public(SECOND, "persona", "1.0.0"),
    ];
    let (mut rt, other) = super::super::two_windows_of(SIZE);
    let serving = here.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        stand_by(s, &serving, listed);
        s.show_view_keyed(alfonso_core::panes::catalog::TITLE);
    });
    in_window(&mut rt, &other, |s, tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        s.open_view_keyed(alfonso_core::panes::catalog::TITLE, tx);
    });
    settle(&mut rt, 2);
    rt.update(|s, _| approval_ready_for_test(s));
    settle(&mut rt, 3);

    ready_review(&mut rt, PERSONA, true);
    assert!(spoken(&rt, "Needs approval on Studio"));
    assert!(spoken(&rt, "No approval needed on Studio"));
    here.queue(Op::CatalogReviewApply, lost());
    press(&mut rt, INSTALL);
    until(&mut rt, "the approval's answer lost", |rt| {
        shows(rt, &lost_words("Studio"))
    });
    let key = attempt_key(&rt).expect("the approval sent");
    let attempt = rt
        .state
        .data
        .cloud_catalog
        .reviews
        .attempts
        .get(&key)
        .unwrap();
    assert_eq!(attempt.marked, [release(FLOW)], "the stored marked set");

    for name in [SECOND, FLOW] {
        let pick = pick_of(name, name == SECOND);
        open_in(&mut rt, &other, name, pick);
        let shown =
            |rt: &mut Runtime<App>| lines_in(rt, &other).iter().any(|l| l == PENDING_PERSONA);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !shown(&mut rt) {
            assert!(
                Instant::now() < deadline,
                "{name}: the second window never said the approval is pending: {:?}",
                lines_in(&mut rt, &other)
            );
        }
        let (approve, view_status) = rt
            .with_window(&other, |b| {
                (
                    super::super::control(b, INSTALL).is_some(),
                    super::super::control(b, VIEW_STATUS).is_some(),
                )
            })
            .unwrap();
        assert!(!approve && view_status, "{name}: Approve {approve}");
        rt.with_window(&other, |b| {
            b.update(|_, tx| crate::ui::focus(tx, crate::dialog::SURFACE));
            b.frame(1.);
            super::super::key(b, rune::Key::Enter);
            settle(b, 3);
        });
        assert_eq!(here.count(Op::CatalogReviewApply), 1, "{name}");
        assert!(
            opened_in(&rt, &other).is_some_and(|opened| opened.dialog.attempt_key().is_none()),
            "{name}: the second window took the pending approval as its own"
        );
        rt.with_window(&other, |b| super::super::press(b, CANCEL));
        settle(&mut rt, 3);
    }
    assert_eq!(here.count(Op::CatalogReviewPrepare), 3);

    // The flow is approved here: its status says so, and the list read
    // after it no longer marks the flow.
    here.set(list(vec![
        installed(PERSONA, "persona", false, None),
        installed(SECOND, "persona", false, None),
        installed(FLOW, "flow", false, Some(&[PERSONA, SECOND])),
        installed(SKILL, "skill", true, None),
    ]));
    here.queue(Op::CatalogReviewStatus, status_applied());
    press(&mut rt, ACT);
    until(&mut rt, "the receipt", |rt| {
        shows(rt, "Approved @example/flow-board-tidy 1.0.0 for Studio.")
    });
    assert!(
        !super::super::lines(&rt)
            .iter()
            .any(|l| l.contains("Approved @example/persona"))
    );
    assert_eq!(here.status_keys(), std::slice::from_ref(&key));
    press(&mut rt, CANCEL);
    until(&mut rt, "the receipt closed", |rt| !reviewing(rt));
    until(&mut rt, "the list read after the approval", list_current);
    for name in [PERSONA, SECOND] {
        pick(&mut rt, name, Pick::Package(name.into()));
        settle(&mut rt, 3);
        assert!(
            approve_button(&rt, name).is_none(),
            "{name} still offers it"
        );
    }
    pick(&mut rt, SKILL, pick_of(SKILL, false));
    until(&mut rt, "the skill's own approval", |rt| {
        approve_button(rt, SKILL).is_some_and(|(_, enabled)| enabled)
    });
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
    assert_eq!(here.count(Op::CatalogReviewStatus), 1);
    assert_eq!(here.count(Op::CatalogReviewPrepare), 3);
}

/// The side's "Review update…" for the flow.
fn update_button(rt: &Runtime<App>) -> String {
    format!("catalog-{}-review-update", pane_of(rt, Component::Package))
}

/// Opens the update of the flow to 2.0.0 from its side, once this
/// computer's Fonsos and Projects offers 2.0.0 for its installed 1.0.0.
fn open_update(rt: &mut Runtime<App>) {
    pick(rt, FLOW, Pick::Package(FLOW.into()));
    until(rt, "the flow's installed row", |rt| {
        let remove = format!("catalog-{}-remove", pane_of(rt, Component::Package));
        super::super::control(rt, &remove).is_some()
    });
    rt.update(|s, _| crate::panes::catalog::lifecycle_scenes::offer(s, FLOW, "2.0.0"));
    let button = update_button(rt);
    until(rt, "Review update\u{2026}", |rt| {
        super::super::control(rt, &button).is_some_and(|e| !e.disabled)
    });
    press(rt, &button);
    until(rt, "the update's review", reviewing);
}

/// The update of the flow went out first and its answer was lost: the
/// approval of the flow opens a review of its own, which takes nothing of
/// the update, and its Approve sends nothing. Then the other way round:
/// with the approval lost, the update's review says the approval is
/// pending, offers no Update, and takes nothing of the approval. One write
/// each time.
#[test]
fn a_pending_update_and_an_approval_of_the_same_flow_block_each_other_in_both_orders() {
    let installed_flow = || list(vec![installed(FLOW, "flow", true, None)]);
    let listed = || vec![public(FLOW, "flow", "2.0.0")];

    // The update first.
    let here = Here::new(installed_flow());
    let mut rt = window(SIZE, &here, listed());
    open_update(&mut rt);
    until(&mut rt, "Update ready", |rt| approve(rt) == Some(true));
    assert_eq!(
        here.sent(Op::CatalogReviewPrepare),
        [json!({"change": {"update": {"name": FLOW, "version": "2.0.0"}}, "review": "v2"})]
    );
    here.queue(Op::CatalogReviewApply, lost());
    press(&mut rt, INSTALL);
    until(&mut rt, "the update's answer lost", |rt| {
        shows(rt, words::LOST)
    });
    let update = attempt_key(&rt).expect("the update sent");
    press(&mut rt, CANCEL);
    until(&mut rt, "the update's review closed", |rt| !reviewing(rt));
    open_here(&mut rt, FLOW, true);
    until(&mut rt, "the approval's review prepared", |_| {
        here.count(Op::CatalogReviewPrepare) == 2
    });
    settle(&mut rt, 5);
    let operation = opened(&rt)
        .expect("the approval's review")
        .dialog
        .opening()
        .operation;
    assert_eq!(operation, Operation::ApproveHere);
    assert_ne!(attempt_key(&rt).as_deref(), Some(update.as_str()));
    assert!(attempt_key(&rt).is_none(), "the approval took the update");
    assert_ne!(approve(&rt), Some(true), "Approve stands ready");
    let before = drawn(&rt);
    press_every_way(&mut rt, &before);
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
    assert!(
        rt.state
            .data
            .cloud_catalog
            .reviews
            .attempts
            .unresolved_approvals()
            .all(|attempt| attempt.tuple.operation != Operation::ApproveHere)
    );

    // The approval first.
    let here = Here::new(installed_flow());
    let mut rt = window(SIZE, &here, listed());
    ready_review(&mut rt, FLOW, true);
    here.queue(Op::CatalogReviewApply, lost());
    press(&mut rt, INSTALL);
    until(&mut rt, "the approval's answer lost", |rt| {
        shows(rt, &lost_words("Studio"))
    });
    let approval = attempt_key(&rt).expect("the approval sent");
    press(&mut rt, CANCEL);
    until(&mut rt, "the approval's review closed", |rt| !reviewing(rt));
    open_update(&mut rt);
    until(
        &mut rt,
        "the update's review says the approval is pending",
        |rt| shows(rt, PENDING_FLOW),
    );
    let operation = opened(&rt)
        .expect("the update's review")
        .dialog
        .opening()
        .operation;
    assert_eq!(operation, Operation::Update);
    assert_ne!(attempt_key(&rt).as_deref(), Some(approval.as_str()));
    assert_eq!(approve(&rt), None, "Update is offered");
    assert!(super::super::control(&rt, VIEW_STATUS).is_some());
    return_on_dialog(&mut rt);
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
    assert_eq!(here.count(Op::CatalogReviewPrepare), 2);
}

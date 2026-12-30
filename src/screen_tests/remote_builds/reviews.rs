//! Drafts and reviews when the answer is lost. A module that stays visible
//! with a hidden change in its draft keeps the whole draft, counts it, and
//! offers Discard for all of it, but no way to review or apply it. A review
//! already under way for such a draft closes unsent, and nothing it began
//! is sent later. A module the rule hides whole keeps its draft out of
//! reach until the answer returns. Drafts and reviews of other modules go
//! on as they were.

use alfonso_core::gate::Operation;
use alfonso_core::panes::settings::review::PlanAnswer;
use alfonso_core::wire::settings::{PlanView, decode_plan};

use super::*;
use crate::source::settings_reads::take_level_plan;

mod sent;

/// The pinned Everywhere edit plan made over to `module`, whose rows are
/// `rows`: each a setting's path with its value before and after.
fn plan(module: &str, rows: &[(&str, Value, Value)]) -> PlanView {
    let mut body: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-settings-v1/plan-edit.json"
    ))
    .unwrap();
    let changeset = &mut body["reply"]["view"]["plan"]["changeset"];
    changeset["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!(module);
    changeset["fields"] = rows
        .iter()
        .map(|(path, old, new)| {
            json!({
                "module_id": module, "project_id": null, "path": path,
                "old": {"kind": "value", "value": old}, "old_source": "default",
                "new": {"kind": "value", "value": new}, "new_source": "user",
                "apply": "live", "reasons": []
            })
        })
        .collect();
    decode_plan(&serde_json::to_vec(&body["reply"]).unwrap()).unwrap()
}

/// What Apply on the review card of `module`'s draft would authorize.
fn approval(rt: &Runtime<App>, module: &str) -> (PlanId, Operation) {
    let s = &rt.state;
    let card = Driver::level_review(&s.data)
        .card(
            &s.data.settings,
            Driver::level_reads(&s.data),
            &key(module),
            Driver::owner(s, FIRST),
        )
        .and_then(|card| card.approve)
        .expect("the card offers Apply");
    (card.plan, card.operation)
}

/// Presses the group's switch, so the draft holds a hidden change.
fn switch_on(rt: &mut Runtime<App>) {
    let switch = control_key(pane(rt), ENABLED);
    click_on(rt, &switch);
    assert_eq!(change(rt, AFT, ENABLED), Some(EditAction::Set(json!(true))));
}

/// A draft holding a change the rule hides, alone, beside one it shows, or
/// as a value typed into the group that still needs fixing: once the answer
/// is lost the foot counts every change and offers Discard, but Review…
/// can't be pressed, by pointer or by keyboard, and nothing is planned or
/// applied. Discard takes the whole draft, and Remote Builds' twin keeps
/// its own.
#[test]
fn a_draft_with_a_hidden_change_can_be_discarded_but_not_reviewed() {
    let cases = [
        ("hidden only", true, None),
        ("mixed", true, Some("5")),
        ("to fix", false, Some("5")),
    ];
    for (case, switch, local) in cases {
        let mut rt = fleet(Page::Module(AFT.into()));
        let watch = grant(&mut rt);
        wait_for(&mut rt, |rt| control(rt, ENABLED));
        if switch {
            switch_on(&mut rt);
        } else {
            type_into(&mut rt, LIMIT, "abc");
            assert!(!draft(&rt, AFT).unwrap().issues().is_empty(), "{case}");
        }
        if let Some(value) = local {
            type_into(&mut rt, LOCAL, value);
        }
        rt.update(|s, _| {
            let twin = key(TWIN);
            let mut forms = s.data.settings.draft_forms(&twin).unwrap();
            assert!(forms.stage(POOL, EditAction::Set(json!(4))));
        });
        let held = draft(&rt, AFT).expect("the draft");
        let beside = draft(&rt, TWIN).expect("the twin's draft");

        deny(&mut rt, &watch);
        wait_for(&mut rt, |rt| !control(rt, ENABLED));
        assert_eq!(draft(&rt, AFT).as_ref(), Some(&held), "{case}");
        assert_eq!(
            text_of(&rt, SUMMARY),
            Some(unsaved(&rt, AFT, held.held().len())),
            "{case}"
        );
        if !switch {
            assert!(shows(&rt, &words::fix_count(1)), "{case}: the count to fix");
        }
        for (_, words) in GROUP {
            assert!(!shows(&rt, words), "{case}: {words}");
        }
        assert!(disabled(&rt, REVIEW) && !disabled(&rt, DISCARD), "{case}");

        click_on(&mut rt, REVIEW);
        rt.update(|_, tx| tx.focus(REVIEW.to_owned(), true));
        push(&mut rt, Key::Enter);
        rt.update(|s, _| Driver::review_level(s, FIRST, &key(AFT)));
        settle(&mut rt, 3);
        assert!(plans(&rt).is_empty(), "{case}: nothing is planned");
        assert_eq!(applies(&rt), 0, "{case}");
        assert_eq!(draft(&rt, AFT).as_ref(), Some(&held), "{case}");

        click_on(&mut rt, DISCARD);
        assert_eq!(draft(&rt, AFT), None, "{case}: Discard takes it all");
        assert_eq!(draft(&rt, TWIN), Some(beside), "{case}: the twin's stays");
    }
}

/// A review of a draft with a hidden change, waiting for its plan or
/// showing Apply, closes unsent when the answer is lost. Apply as it was
/// drawn, the keys that press it, a press saved from its card and a plan
/// that comes late send nothing. The draft stays whole, and Discard takes
/// it.
#[test]
fn losing_the_answer_closes_an_unsent_review_and_sends_nothing() {
    lose_during_review(false);
}

#[test]
fn a_change_withheld_in_a_remote_builds_review_is_neither_shown_nor_applied() {
    lose_during_review(true);
}

fn lose_during_review(planned: bool) {
    let case = if planned { "showing Apply" } else { "planning" };
    let mut rt = fleet(Page::Module(AFT.into()));
    let watch = grant(&mut rt);
    wait_for(&mut rt, |rt| control(rt, ENABLED));
    switch_on(&mut rt);
    type_into(&mut rt, LOCAL, "5");
    let held = draft(&rt, AFT);
    click_on(&mut rt, REVIEW);
    let [id] = plans(&rt).try_into().expect("one plan is asked for");
    let made = plan(
        AFT,
        &[
            (ENABLED, json!(false), json!(true)),
            (LOCAL, json!(1), json!(5)),
        ],
    );
    let mut saved = None;
    if planned {
        let answer = PlanAnswer::Plan(made.clone());
        rt.update(|s, _| take_level_plan(&mut s.data, &id, answer));
        wait_for(&mut rt, |rt| rect_of(rt, APPLY).is_some());
        assert!(
            !sent::hidden_said(&rt).is_empty(),
            "the whole plan is shown with proof"
        );
        saved = Some((rect_of(&rt, APPLY).unwrap(), approval(&rt, AFT)));
    }

    rt.update(|s, _| watch.end(&mut s.data));
    settle(&mut rt, 3);
    assert!(
        Driver::level_review(&rt.state.data).unsent().is_none(),
        "{case}"
    );
    assert!(rect_of(&rt, APPLY).is_none(), "{case}");
    if let Some((at, (approve, operation))) = saved {
        click(&mut rt, at);
        crate::screen_tests::press_return(&mut rt, true);
        rt.update(move |s, tx| Driver::approve_level(s, &approve, APPLY, operation, tx));
    }
    rt.update(|s, _| take_level_plan(&mut s.data, &id, PlanAnswer::Plan(made)));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, APPLY).is_none(), "{case}: a late plan");
    assert!(
        control(&rt, ENABLED),
        "{case}: the setting still stands on the page"
    );
    assert!(
        sent::hidden_said(&rt).is_empty(),
        "{case}: no unverified setting is in the review"
    );
    assert_eq!(applies(&rt), 0, "{case}: nothing is applied");
    assert_eq!(draft(&rt, AFT), held, "{case}");
    if rt.state.windows.first().dialog.is_some() {
        close_dialog(&mut rt);
    }
    click_on(&mut rt, DISCARD);
    assert_eq!(draft(&rt, AFT), None, "{case}");
}

/// A review of the twin's draft goes on when the answer is lost, though
/// AFT holds a hidden change: it stays unsent with its Apply.
#[test]
fn a_review_of_another_module_goes_on_when_the_answer_is_lost() {
    let mut rt = fleet(Page::Module(AFT.into()));
    let watch = grant(&mut rt);
    wait_for(&mut rt, |rt| control(rt, ENABLED));
    switch_on(&mut rt);
    let held = draft(&rt, AFT);
    click_nav(&mut rt, TWIN);
    wait_for(&mut rt, |rt| control(rt, POOL));
    type_into(&mut rt, POOL, "4");
    click_on(&mut rt, REVIEW);
    let [id] = plans(&rt).try_into().expect("one plan is asked for");
    let made = plan(TWIN, &[(POOL, json!(2), json!(4))]);
    rt.update(|s, _| take_level_plan(&mut s.data, &id, PlanAnswer::Plan(made)));
    wait_for(&mut rt, |rt| rect_of(rt, APPLY).is_some());

    rt.update(|s, _| watch.end(&mut s.data));
    settle(&mut rt, 3);
    assert_eq!(Driver::level_review(&rt.state.data).unsent(), Some(&id));
    assert!(rect_of(&rt, APPLY).is_some(), "the twin's Apply stays");
    assert_eq!(draft(&rt, AFT), held);
    assert_eq!(change(&rt, TWIN, POOL), Some(EditAction::Set(json!(4))));
}

/// A denial hides the draft without deleting it. A pointer captured by
/// Discard for one account cannot discard it in another account; a fresh
/// press still can. Only a new draft can be reviewed in the new account.
#[test]
fn a_denied_modules_draft_is_kept_but_cannot_be_reviewed_in_another_account() {
    let mut rt = fleet(Page::Module(MOTOR.into()));
    let watch = grant(&mut rt);
    wait_for(&mut rt, |rt| control(rt, POOL));
    type_into(&mut rt, POOL, "5");
    wait_for(&mut rt, |rt| rect_of(rt, DISCARD).is_some());
    let held = draft(&rt, MOTOR).expect("the draft");

    deny(&mut rt, &watch);
    wait_for(&mut rt, |rt| !control(rt, POOL));
    for key in [DISCARD, REVIEW, SUMMARY] {
        assert!(rect_of(&rt, key).is_none(), "{key}");
    }
    assert!(!in_list(&rt, MOTOR));
    assert_eq!(own_page(&rt), Page::Module(MOTOR.into()));
    let mut discarded = true;
    rt.update(|s, _| discarded = Driver::discard_draft(s, FIRST, &key(MOTOR)));
    assert!(!discarded);
    assert_eq!(draft(&rt, MOTOR).as_ref(), Some(&held));

    rt.update(|s, _| watch.relist(&mut s.data));
    answer(&mut rt, positive(ACCOUNT, START));
    wait_for(&mut rt, |rt| rect_of(rt, DISCARD).is_some());
    assert_eq!(draft(&rt, MOTOR).as_ref(), Some(&held));

    // The account changes while the pointer is down.
    let [x, y, w, h] = rect_of(&rt, DISCARD).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 2);
    let before = proof(&rt);
    rt.update(|s, _| {
        watch.end(&mut s.data);
        watch.relist(&mut s.data);
    });
    answer(&mut rt, positive("00000000000000bb", START));
    assert!(proof(&rt).is_some() && proof(&rt) != before);
    wait_for(&mut rt, |rt| rect_of(rt, DISCARD).is_some());
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(draft(&rt, MOTOR).as_ref(), Some(&held), "the held press");
    assert!(disabled(&rt, REVIEW));
    rt.update(|s, _| Driver::review_level(s, FIRST, &key(MOTOR)));
    assert!(plans(&rt).is_empty());

    click_on(&mut rt, DISCARD);
    assert_eq!(draft(&rt, MOTOR), None);
    type_into(&mut rt, POOL, "6");
    click_on(&mut rt, REVIEW);
    assert_eq!(plans(&rt).len(), 1, "Review… asks for a plan");
}

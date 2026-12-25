//! The connection ending and routing stopping to serve the page while a
//! save runs, before its apply was sent.

use super::*;

/// A save at every point before its apply is sent, with whether a plan came.
fn before_the_apply() -> [(&'static str, Rig, bool); 5] {
    let mut pressed = Rig::changed();
    pressed.press();
    [
        ("pressed", pressed, false),
        ("the plan asked for", Rig::planning(), false),
        ("the plan passed", Rig::planned(), true),
        ("the check read asked for", Rig::checking(), true),
        ("the check read passed", Rig::check_passed(), true),
    ]
}

/// Every answer the save could still get comes too late.
#[track_caller]
fn ignores_late_answers(rig: &mut Rig, why: &str) {
    let Some(id) = rig.step else { return };
    let page = decoded(&sample(PAGE_CHANGE));
    assert!(!rig.answers_plan(id, plan_answer(plan())), "{why}");
    assert!(!rig.save.checked(id, Ok(page), &mut rig.draft), "{why}");
}

#[test]
fn another_connection_before_the_apply_ends_the_save_and_asks_the_draft_again() {
    for (why, mut rig, _) in before_the_apply() {
        rig.link(true, true);
        // Neither the next step nor a discard of the plan goes out.
        rig.sends(&[again()]);
        assert_eq!(
            rig.says(),
            Some(Says::NotSaved(NotSaved::LinkChanged)),
            "{why}"
        );
        assert_eq!(rig.draft.off(), Some(Off::AskingAgain), "{why}");
        rig.keeps_the_draft();
        ignores_late_answers(&mut rig, why);
        rig.sends(&[]);
        rig.page(&sample(PAGE_CHANGE));
        // The person may save again, with a plan of its own.
        rig.press();
        rig.sends(&[plan_call()]);
    }
}

#[test]
fn a_connection_that_ended_before_the_apply_leaves_the_draft_until_the_next() {
    for (why, mut rig, _) in before_the_apply() {
        rig.link(false, false);
        rig.sends(&[]);
        // The page isn't served now, and the draft says that.
        assert_eq!(rig.draft.off(), Some(Off::NotEligible), "{why}");
        assert_eq!(rig.says(), None, "{why}");
        assert!(!rig.save.runs() && rig.save.can_discard(&rig.draft));
        ignores_late_answers(&mut rig, why);
        rig.link(true, true);
        rig.sends(&[again()]);
        rig.keeps_the_draft();
    }
}

/// An answer can come in before the app calls [`Save::poll`] for the new
/// connection.
#[test]
fn an_answer_over_the_old_connection_is_no_answer() {
    let mut rig = Rig::planning();
    rig.draft.link_changed(true);
    ignores_late_answers(&mut rig, "planning");
    let mut rig = Rig::checking();
    rig.draft.link_changed(true);
    ignores_late_answers(&mut rig, "checking");
    rig.sends(&[again()]);
}

#[test]
fn a_page_routing_stops_serving_before_the_apply_is_not_saved() {
    for (why, mut rig, planned) in before_the_apply() {
        assert!(rig.draft.set_eligible(false));
        let discards = vec![discard_call(); usize::from(planned)];
        rig.sends(&discards);
        assert!(!rig.save.runs(), "{why}");
        assert_eq!(rig.draft.off(), Some(Off::NotEligible), "{why}");
        assert_eq!(rig.says(), None, "{why}");
        rig.keeps_the_draft();
        assert!(rig.save.can_discard(&rig.draft), "{why}");
        // Once it is served again the draft is asked again, and nothing of
        // the old save goes on.
        assert!(rig.draft.set_eligible(true));
        rig.sends(&[again()]);
        assert_eq!(rig.says(), None, "{why}");
    }
}

#[test]
fn served_again_at_once_the_save_has_still_ended() {
    let mut rig = Rig::checking();
    rig.draft.set_eligible(false);
    rig.sends(&[discard_call()]);
    rig.draft.set_eligible(true);
    assert!(!rig.save.checked(
        rig.step.unwrap(),
        Ok(decoded(&sample(PAGE_CHANGE))),
        &mut rig.draft
    ));
    rig.sends(&[again()]);
}

#[test]
fn a_plan_that_comes_after_routing_stopped_serving_the_page_is_given_back() {
    let mut rig = Rig::planning();
    let id = rig.step.unwrap();
    rig.draft.set_eligible(false);
    rig.sends(&[]);
    rig.draft.set_eligible(true);
    rig.sends(&[again()]);
    rig.page(&sample(PAGE_CHANGE));
    assert_eq!(rig.draft.off(), None);
    // Another plan would have the same digest, and giving this one back
    // would take that one along. So none is made before this one came.
    assert_eq!(rig.operation(), Err(NotYet::Unsettled));
    assert!(rig.answers_plan(id, plan_answer(plan())));
    assert!(!rig.save.runs());
    rig.sends(&[discard_call()]);
    assert!(!rig.answers_plan(id, plan_answer(plan())));
    rig.press();
    rig.sends(&[plan_call()]);
}

#[test]
fn a_late_plan_is_no_longer_waited_for_once_it_cannot_come_or_be_given_back() {
    // It failed.
    let mut rig = Rig::planning();
    rig.draft.set_eligible(false);
    rig.sends(&[]);
    rig.plan(PlanAnswer::Lost);
    rig.sends(&[]);
    rig.draft.set_eligible(true);
    rig.sends(&[again()]);
    rig.page(&sample(PAGE_CHANGE));
    assert!(rig.operation().is_ok());

    // Its connection ended.
    let mut rig = Rig::planning();
    let id = rig.step.unwrap();
    rig.draft.set_eligible(false);
    rig.sends(&[]);
    rig.link(true, true);
    rig.sends(&[again()]);
    rig.page(&sample(PAGE_CHANGE));
    assert!(rig.operation().is_ok());
    assert!(!rig.answers_plan(id, plan_answer(plan())));
    rig.sends(&[]);

    // It shows a change that waits for approval on its own.
    let mut rig = Rig::planning();
    rig.draft.set_eligible(false);
    rig.sends(&[]);
    rig.computer.names_pending(Some(DIGEST));
    rig.plan(plan_answer(plan()));
    rig.sends(&[]);
}

/// A plan is given back only over the connection it was made on, also when
/// that one ends between the answer and the next call.
#[test]
fn no_plan_is_given_back_over_another_connection() {
    let mut rig = Rig::applying();
    rig.apply(ApplyAnswer::Declined);
    rig.link(true, true);
    rig.sends(&[again()]);
}

#[test]
fn an_apply_that_was_sent_counts_though_routing_stopped_serving_the_page() {
    let mut rig = Rig::applying();
    rig.draft.set_eligible(false);
    rig.sends(&[]);
    assert_eq!(rig.says(), Some(Says::Saving));
    assert_eq!(rig.draft.off(), Some(Off::Saving));
    rig.apply(ApplyAnswer::Applied);
    // The module's list of settings takes over, and the words are spoken.
    assert_eq!(rig.says(), Some(Says::Saved(TakesEffect::AtOnce)));
    assert!(!rig.draft.stands());
    rig.sends(&[]);
    rig.draft.set_eligible(true);
    rig.sends(&[read()]);

    let mut rig = Rig::applying();
    rig.draft.set_eligible(false);
    rig.sends(&[]);
    rig.apply(ApplyAnswer::Declined);
    assert_eq!(rig.says(), None);
    assert_eq!(rig.draft.off(), Some(Off::NotEligible));
    rig.keeps_the_draft();
    rig.sends(&[discard_call()]);
    // Back again, the ending is still the last word about the draft.
    rig.draft.set_eligible(true);
    assert_eq!(rig.says(), Some(Says::NotSaved(NotSaved::Declined)));
    rig.sends(&[again()]);
}

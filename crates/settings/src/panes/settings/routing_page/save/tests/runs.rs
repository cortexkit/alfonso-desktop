//! A save that goes through, and what the page does meanwhile and after.

use super::*;

#[test]
fn a_save_is_one_plan_one_check_read_one_apply_and_one_read() {
    let mut rig = Rig::changed();
    rig.press();
    assert_eq!(rig.draft.off(), Some(Off::Saving));
    rig.sends(&[plan_call()]);
    rig.plan(plan_answer(plan()));
    rig.sends(&[check_call()]);
    rig.check(Ok(decoded(&sample(PAGE_CHANGE))));
    rig.sends(&[apply_call()]);
    assert_eq!(rig.says(), Some(Says::Saving));
    rig.apply(ApplyAnswer::Applied);

    assert_eq!(rig.says(), Some(Says::Saved(TakesEffect::AtOnce)));
    assert!(!rig.save.runs() && !rig.draft.holds_change());
    assert_eq!(rig.draft.off(), Some(Off::Reading));
    rig.sends(&[read()]);
    rig.page(&with(
        sample(PAGE),
        "/base",
        json!({"generation": 18, "digest": "sha256:2222"}),
    ));
    assert_eq!(rig.draft.off(), None);
    rig.sends(&[]);
}

#[test]
fn the_saved_message_stays_while_the_read_after_it_fails_and_is_tried_again() {
    let mut rig = Rig::applying();
    rig.draft.shown_in(2);
    rig.apply(ApplyAnswer::Applied);
    let saved = Some(Says::Saved(TakesEffect::AtOnce));
    rig.sends(&[read()]);
    // Nothing is asked about the old settings: no change, no simulation and
    // no other save.
    for off in [Off::Reading, Off::ReadFailed(rig.read.unwrap())] {
        if off != Off::Reading {
            let read = rig.read.unwrap();
            assert!(rig.draft.answered(read, Err(Failure::Unreachable)));
        }
        assert_eq!(rig.draft.off(), Some(off));
        assert!(rig.draft.press(&change(), By::Press).is_err());
        assert_eq!(rig.draft.draft(), None);
        assert_eq!(rig.operation(), Err(NotYet::Unsettled));
        assert_eq!(rig.says(), saved);
        rig.sends(&[]);
    }
    // One window leaves the page.
    rig.draft.shown_in(1);
    assert_eq!(rig.says(), saved);
    assert!(rig.draft.try_again(rig.read.unwrap()));
    rig.sends(&[read()]);
    rig.page(&sample(PAGE));
    assert_eq!(rig.draft.off(), None);
    assert_eq!(rig.says(), saved, "until the next press on a tab");
    assert!(rig.save.pressed());
    assert_eq!(rig.says(), None);
    assert!(!rig.save.pressed());
}

#[test]
fn settings_that_wait_for_a_restart_are_not_said_to_work_at_once() {
    let wait = |daemon, next| Transition {
        module_id: "striatum".into(),
        transition: "example".into(),
        explanation: String::new(),
        waits_for_daemon_restart: daemon,
        waits_for_next_start: next,
    };
    for (daemon, next, expected) in [
        (false, false, TakesEffect::AtOnce),
        (true, false, TakesEffect::AfterRestart),
        (false, true, TakesEffect::AtNextStart),
        (true, true, TakesEffect::AfterRestart),
    ] {
        let mut plan = plan();
        plan.transitions.push(wait(daemon, next));
        let mut rig = Rig::applying_as(plan.clone());
        rig.apply(ApplyAnswer::Applied);
        assert_eq!(rig.says(), Some(Says::Saved(expected)));
        // Also when only the module's settings told that it was saved.
        let mut rig = Rig::applying_as(plan);
        rig.apply(ApplyAnswer::Lost);
        rig.sends(&[show_call()]);
        rig.show(Some(show_of(own_after(2))));
        assert_eq!(rig.says(), Some(Says::Saved(expected)));
    }
}

#[test]
fn only_an_apply_that_may_ask_is_said_to_wait_for_the_person() {
    for (unstamped, tightening_only, expected) in [
        (false, false, Says::WaitingForCheck),
        (true, false, Says::Saving),
        (false, true, Says::Saving),
    ] {
        let mut plan = plan();
        plan.unstamped = unstamped;
        plan.tightening_only = tightening_only;
        let mut rig = Rig::planned_as(plan);
        assert_eq!(rig.says(), Some(Says::Saving));
        rig.sends(&[check_call()]);
        assert_eq!(rig.says(), Some(Says::Saving));
        rig.check(Ok(decoded(&sample(PAGE_CHANGE))));
        rig.sends(&[apply_call()]);
        assert_eq!(rig.says(), Some(expected));
    }
}

/// While a save runs, the person tries everything in another window, and
/// Subconscious reports that the module's settings changed.
fn meddle(rig: &mut Rig, pressed: &Operation) {
    assert!(!rig.tries(pressed));
    assert!(rig.draft.press(&another(), By::Press).is_err());
    assert!(!rig.save.can_discard(&rig.draft) && !rig.save.discard(&mut rig.draft));
    rig.save.pressed();
    rig.draft.read_again();
    rig.draft.shown_in(2);
    rig.draft.shown_in(1);
    assert!(!rig.draft.simulation_refused(&decoded(&sample(PAGE)).base));
}

#[test]
fn nothing_else_is_sent_while_a_save_runs() {
    let mut rig = Rig::changed();
    let pressed = rig.operation().unwrap();
    rig.press();
    meddle(&mut rig, &pressed);
    rig.sends(&[plan_call()]);
    meddle(&mut rig, &pressed);
    rig.plan(plan_answer(plan()));
    meddle(&mut rig, &pressed);
    rig.sends(&[check_call()]);
    meddle(&mut rig, &pressed);
    rig.check(Ok(decoded(&sample(PAGE_CHANGE))));
    meddle(&mut rig, &pressed);
    rig.sends(&[apply_call()]);
    meddle(&mut rig, &pressed);
    // The one read after the ending answers the watch too.
    rig.apply(ApplyAnswer::Applied);
    rig.sends(&[read()]);
    rig.page(&sample(PAGE));
    rig.sends(&[]);
}

#[test]
fn a_watch_report_during_a_save_that_ends_otherwise_is_read_after_it() {
    let mut rig = Rig::applying();
    rig.draft.read_again();
    rig.sends(&[]);
    rig.apply(ApplyAnswer::Declined);
    rig.sends(&[discard_call(), again()]);
    assert_eq!(rig.draft.off(), None, "a refresh, so the controls work");
}

#[test]
fn an_answer_that_nothing_waits_for_changes_nothing() {
    let mut rig = Rig::planning();
    let id = rig.step.unwrap();
    rig.plan(plan_answer(plan()));
    assert!(!rig.answers_plan(id, PlanAnswer::Lost));
    rig.sends(&[check_call()]);
    assert!(!rig.answers_plan(id, plan_answer(plan())));
    rig.sends(&[]);
    assert_eq!(rig.says(), Some(Says::Saving));
}

//! Every way a save ends without its settings being saved, on the
//! connection it began on.

use super::*;

/// What a save leaves: the draft kept and working, with these words, and
/// this many plans given back.
#[track_caller]
fn kept(mut rig: Rig, why: NotSaved, discards: usize) -> Rig {
    assert_eq!(rig.says(), Some(Says::NotSaved(why)));
    assert_eq!(rig.draft.off(), None);
    assert!(!rig.save.runs());
    rig.sends(&vec![discard_call(); discards]);
    rig
}

/// The draft kept only to be discarded. The draft itself says why, and
/// nothing is asked before Discard.
#[track_caller]
fn stale(mut rig: Rig, discards: usize) {
    assert_eq!(rig.says(), None);
    assert_eq!(rig.draft.off(), Some(Off::Stale));
    rig.keeps_the_draft();
    rig.sends(&vec![discard_call(); discards]);
    rig.draft.read_again();
    rig.sends(&[]);
    assert!(rig.save.discard(&mut rig.draft));
    rig.sends(&[read()]);
}

#[test]
fn a_plan_that_never_came_leaves_nothing_to_give_back() {
    for (answer, why) in [
        (
            PlanAnswer::Refused("no store".into()),
            NotSaved::Refused(vec!["no store".into()]),
        ),
        (PlanAnswer::Lost, NotSaved::NoAnswer),
    ] {
        let mut rig = Rig::planning();
        rig.plan(answer);
        kept(rig, why, 0).keeps_the_draft();
    }
    let mut rig = Rig::planning();
    rig.plan(PlanAnswer::Changed);
    stale(rig, 0);
}

#[test]
fn a_plan_with_refusals_says_why_and_is_given_back() {
    let mut refused = plan();
    refused.refusals = vec![
        refusal("value_invalid", "must be a whole number"),
        refusal("layer_not_served", "not here"),
    ];
    refused.refusals[1].path = "/not/a/setting".into();
    let mut rig = Rig::planning();
    rig.plan(plan_answer(refused));
    let reasons = vec![
        "Quality at 100: must be a whole number".into(),
        "Workspace and project settings can’t be changed here yet.".into(),
    ];
    kept(rig, NotSaved::Refused(reasons), 1).keeps_the_draft();

    // The one refusal that says other settings are saved now.
    let mut changed = plan();
    changed.refusals = vec![refusal("config_changed_since_review", "changed")];
    let mut rig = Rig::planning();
    rig.plan(plan_answer(changed));
    stale(rig, 1);
}

#[test]
fn a_plan_that_is_not_exactly_the_edits_is_given_back() {
    let mut missing = plan();
    missing.fields.pop();
    for answer in [plan_answer(missing), PlanAnswer::Unreadable(DIGEST.into())] {
        let mut rig = Rig::planning();
        rig.plan(answer);
        kept(rig, NotSaved::Mismatch, 1).keeps_the_draft();
    }
    // Settings shows this very plan to the person for approval, so it stays.
    let mut rig = Rig::planning();
    rig.computer.names_pending(Some(DIGEST));
    rig.plan(plan_answer(plan()));
    kept(rig, NotSaved::Mismatch, 0).keeps_the_draft();
}

#[test]
fn a_check_read_with_another_effect_is_shown_and_needs_a_new_press() {
    let mut other = with(sample(PAGE_CHANGE), "/changes/warnings", json!([]));
    other["changes"]["tasks"][0]["after"]["refused"]["jobs"] = json!(3);
    let mut rig = Rig::checking();
    rig.check(Ok(decoded(&other)));
    let mut rig = kept(rig, NotSaved::OtherEffect, 1);
    assert_eq!(**rig.draft.page().unwrap(), decoded(&other));
    // The new press is a whole new save, checked against what is shown now.
    rig.press();
    assert_eq!(rig.says(), Some(Says::Saving));
    rig.sends(&[plan_call()]);
    rig.plan(plan_answer(plan()));
    rig.sends(&[check_call()]);
    rig.check(Ok(decoded(&other)));
    rig.sends(&[apply_call()]);
}

#[test]
fn a_check_read_that_failed_or_never_came_keeps_the_draft() {
    for failure in [Failure::Unreachable, Failure::Refused("busy".into())] {
        let mut rig = Rig::checking();
        rig.check(Err(failure));
        kept(rig, NotSaved::Unchecked, 1).keeps_the_draft();
    }
}

#[test]
fn settings_that_changed_by_the_check_read_or_the_apply_make_the_draft_stale() {
    let moved = with(sample(PAGE_CHANGE), "/base/digest", json!("sha256:2222"));
    for answer in [Err(Failure::SettingsChanged(None)), Ok(decoded(&moved))] {
        let mut rig = Rig::checking();
        rig.check(answer);
        stale(rig, 1);
    }
    let mut rig = Rig::applying();
    rig.apply(ApplyAnswer::Changed);
    stale(rig, 1);
}

/// On some computers the settings' generation is 0 and stays 0 whatever is
/// saved. There it can't tell that the file changed between the page's reply
/// and the plan, and the plan may still pass. The check read comes after the
/// plan and compares the digest of the settings, so it does tell.
#[test]
fn a_file_changed_before_the_plan_at_generation_0_is_never_applied() {
    let unstamped = |text| with(sample(text), "/base/generation", json!(0));
    let changed = unstamped(PAGE_CHANGE);
    let mut rig = Rig::reading(&unstamped(PAGE), Computer::read(0)).drafted(&changed);
    rig.press();
    let call = with(plan_call(), "/base_generations/striatum", json!(0));
    rig.sends(&[call]);
    rig.plan(plan_answer(plan()));
    rig.sends(&[json!({"check": draft_of(&changed)})]);
    rig.check(Err(Failure::SettingsChanged(None)));
    assert_eq!(rig.draft.off(), Some(Off::Stale));
    rig.sends(&[discard_call()]);
}

#[test]
fn an_apply_that_was_declined_or_refused_keeps_the_draft() {
    for (answer, why) in [
        (ApplyAnswer::Declined, NotSaved::Declined),
        (
            ApplyAnswer::Refused("no way to approve".into()),
            NotSaved::Refused(vec!["no way to approve".into()]),
        ),
    ] {
        let mut rig = Rig::applying();
        rig.apply(answer);
        let mut rig = kept(rig, why, 1);
        rig.keeps_the_draft();
        // The words go with the next press on a tab, or with Discard.
        assert!(rig.save.pressed());
        assert_eq!(rig.says(), None);
        assert!(rig.operation().is_ok());
    }
    let mut rig = Rig::applying();
    rig.apply(ApplyAnswer::Declined);
    // The old plan is given back before another one is made.
    assert_eq!(rig.operation(), Err(NotYet::Unsettled));
    assert!(rig.save.can_discard(&rig.draft) && rig.save.discard(&mut rig.draft));
    assert_eq!(rig.says(), None);
    assert!(!rig.draft.holds_change());
}

#[test]
fn what_the_draft_says_since_comes_before_how_the_save_ended() {
    let mut rig = Rig::applying();
    rig.apply(ApplyAnswer::Declined);
    rig.draft.read_again();
    rig.turn();
    let refresh = rig.read.unwrap();
    assert!(
        rig.draft
            .answered(refresh, Err(Failure::SettingsChanged(None)))
    );
    assert_eq!(rig.draft.off(), Some(Off::Stale));
    assert_eq!(rig.says(), None);
}

#[test]
fn a_capture_plan_or_one_leaving_a_part_out_is_not_applied() {
    for kind in ["nothing_to_approve", "waiting_modules"] {
        let mut plan = plan();
        if kind == "nothing_to_approve" {
            plan.nothing_to_approve = true;
        } else {
            plan.waiting_modules = vec![crate::wire::settings::WaitingModule {
                module_id: "occipital".into(),
                state: "off".into(),
                message: "Chat Views is off, so its changed settings wait until it runs again."
                    .into(),
            }]
            .into();
        }
        let mut rig = Rig::planning();
        rig.plan(plan_answer(plan));
        kept(rig, NotSaved::Mismatch, 1).keeps_the_draft();
    }
}

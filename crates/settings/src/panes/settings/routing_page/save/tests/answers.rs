//! What Subconscious's replies mean for a save, over its pinned samples.

use subc_client_rs::CallError;
use subc_control::config::ConfigPlanView;

use super::*;

const PLAN: &str = fixture!("config-settings-v1/plan-edit.json");
const APPLY_CHANGED: &str = fixture!("config-settings-v1/apply-changed.json");

fn refused(code: &str, message: &str) -> CallError {
    let body = json!({"code": code, "message": message});
    CallError::Module(serde_json::from_value(body).unwrap())
}

fn unanswered() -> CallError {
    CallError::OutcomeUnknown("the connection ended".into())
}

#[test]
fn a_plan_reply_is_a_plan_a_refusal_or_no_answer() {
    let view: ConfigPlanView =
        serde_json::from_value(sample(PLAN)["reply"]["view"].clone()).unwrap();
    let digest = String::from(view.digest.clone());
    let PlanAnswer::Plan(plan) = PlanAnswer::of(Ok(view)) else {
        panic!("the pinned plan can be read");
    };
    assert_eq!(plan.digest, digest);

    let of = |error| PlanAnswer::of(Err(error));
    assert_eq!(
        of(refused("config_changed_since_review", "changed")),
        PlanAnswer::Changed
    );
    assert_eq!(
        of(refused("module_ungated", "striatum has no schema")),
        PlanAnswer::Refused("This module isn't managed here yet.".into())
    );
    for error in [unanswered(), CallError::NotSent("no link".into())] {
        assert_eq!(of(error), PlanAnswer::Lost);
    }
}

#[test]
fn only_a_refusal_of_the_apply_says_that_nothing_was_saved() {
    let of = |error| ApplyAnswer::of(Err::<(), _>(error));
    assert_eq!(ApplyAnswer::of(Ok(())), ApplyAnswer::Applied);
    let changed = serde_json::from_value(sample(APPLY_CHANGED)["reply"].clone()).unwrap();
    assert_eq!(of(CallError::Module(changed)), ApplyAnswer::Changed);
    assert_eq!(
        of(refused("plan_stale", "a record changed")),
        ApplyAnswer::Changed
    );
    assert_eq!(
        of(refused("operator_declined", "declined")),
        ApplyAnswer::Declined
    );
    assert_eq!(
        of(refused("plan_unknown", "gone")),
        ApplyAnswer::Refused(refusal_sentence("plan_unknown").unwrap().into())
    );
    // The call was handed over, so it may have arrived whatever the error.
    for error in [unanswered(), CallError::NotSent("no link".into())] {
        assert_eq!(of(error), ApplyAnswer::Lost);
    }
}

#[test]
fn settings_that_could_not_be_read_say_nothing() {
    assert_eq!(show_answer(Err(unanswered())), None);
    assert_eq!(
        show_answer(Err(refused("unknown_module", "no such module"))),
        None
    );
}

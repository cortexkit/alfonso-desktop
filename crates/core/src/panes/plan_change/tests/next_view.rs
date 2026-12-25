//! The choice beside Apply now to apply the plan at the runner's next
//! context reduction: when it is offered, what its answers read as, and
//! what the mark and the dialog say once it is set.

use serde_json::json;

use super::super::*;
use super::{flushed, read, reply};
use crate::wire::plan_change as wire;

const NAME: &str = "Clio";

/// The recorded reply after a next-view request, as it read before that
/// request: the runner can take it, and it isn't set yet.
fn offering() -> Pending {
    let mut before = reply(fixture!("plan-change-view-v1/pending-next-view.json"));
    before["apply_mode"] = json!("free_points");
    super::pending_of(&before)
}

fn plan(generation: u64, mode: Option<ApplyMode>) -> Waiting {
    Waiting {
        pending: 1,
        pending_generation: Some(generation),
        apply_mode: mode,
        since_ms: Some(3),
        applies: Some(Applies::Rebuild),
        model_change: Some(false),
        internal_only: Some(false),
    }
}

#[test]
fn the_button_is_offered_only_while_the_runner_can_take_it_and_it_isnt_set() {
    let offering = offering();
    assert!(next_view_offered(&offering));
    assert_eq!(Apply::Ready.next_view_button(&offering), Some(NEXT_VIEW));
    assert_eq!(
        Apply::SendingNextView.next_view_button(&offering),
        Some(SCHEDULING)
    );
    // Apply now on its way, an answered one, or a replaced plan offer none.
    for state in [
        Apply::Sending,
        Apply::Queued { after_turn: false },
        Apply::AtNextView,
        Apply::NothingWaited,
        Apply::Failed(NotApplied::Changed),
        Apply::FailedNextView(NotApplied::Changed),
        Apply::FailedNextView(NotApplied::NextViewUnsupported),
    ] {
        assert_eq!(state.next_view_button(&offering), None, "{state:?}");
    }
    // A press that may not have reached the runner may be made again.
    let lost = Apply::FailedNextView(NotApplied::Unknown("No answer came.".into()));
    assert_eq!(lost.next_view_button(&offering), Some(NEXT_VIEW));

    let set = read(fixture!("plan-change-view-v1/pending-next-view.json"));
    assert!(!next_view_offered(&set), "already set");
    for unsupported in [
        fixture!("plan-change-view-v1/pending-tool-schema.json"),
        fixture!("plan-change-view-v1/pending-facts-only.json"),
        fixture!("plan-change-view-v1/pending-templates-only.json"),
        fixture!("plan-change-view-v1/pending-inherited-explicit.json"),
        fixture!("plan-change-view-v1/pending-inherited-automatic.json"),
    ] {
        let read = read(unsupported);
        assert!(!next_view_offered(&read));
        assert_eq!(Apply::Ready.next_view_button(&read), None);
        assert!(Apply::Ready.offers(wire::When::Now, &read));
    }
    // Without a generation to guard it with, nothing is offered.
    let mut unguarded = offering;
    unguarded.pending_generation = None;
    assert!(!next_view_offered(&unguarded));
}

#[test]
fn an_accepted_or_repeated_request_reads_as_waiting_for_the_next_context_reduction() {
    for answer in [
        fixture!("plan-change-view-v1/flush-next-view.json"),
        fixture!("runner-head-flush-v1/already_pending_next_view.json"),
    ] {
        let mut state = Apply::default();
        state.start_next_view();
        assert!(state.sending() && !state.takes_press());
        assert_eq!(state.button(), APPLY);
        state.finish_for(wire::When::NextView, Ok(flushed(answer)));
        assert_eq!(state, Apply::AtNextView);
        assert_eq!(
            state.answer(NAME),
            Some((
                "Applies at Clio\u{2019}s next context reduction.".into(),
                true
            ))
        );
        // Apply now can still apply it sooner.
        assert!(state.offers(wire::When::Now, &offering()));
        assert_eq!(state.button(), APPLY);
    }
    // A plan that has to apply from the next run anyway says so.
    let mut urgent = flushed(fixture!("plan-change-view-v1/flush-next-view.json"));
    urgent.applies_from_next_run = Some(true);
    let mut state = Apply::default();
    state.finish_next_view(Ok(urgent));
    assert_eq!(state, Apply::Queued { after_turn: false });
}

#[test]
fn a_refused_request_keeps_the_plan_waiting_and_says_why() {
    let mut state = Apply::default();
    state.finish_next_view(Err(NotApplied::NextViewUnsupported));
    assert_eq!(
        state.answer(NAME),
        Some((
            "Clio\u{2019}s runner can\u{2019}t apply it at the next context reduction right now, so the plan still waits.".into(),
            false
        ))
    );
    assert!(state.offers(wire::When::Now, &offering()));
    assert!(!state.offers(wire::When::NextView, &offering()));

    state.finish_next_view(Err(NotApplied::Changed));
    assert_eq!(state.button(), CLOSE);
    assert!(state.answer(NAME).unwrap().0.contains("Reopen"));

    state.finish_next_view(Err(NotApplied::Unknown("No answer came.".into())));
    assert_eq!(
        state.answer(NAME).unwrap().0,
        "No answer came. It may have been set; press Apply on next context reduction again to make sure."
    );
}

#[test]
fn the_deadline_is_named_only_while_it_is_ahead() {
    let zone = Zone::Utc;
    let now = 1_700_000_000_000; // 22:13 UTC, 14 Nov 2023
    assert_eq!(
        by_itself(Some(now + 6 * 3_600_000), now, zone).as_deref(),
        Some("If none comes by 15 Nov 04:13, it applies by itself then.")
    );
    assert_eq!(
        by_itself(Some(now + 60_000), now, zone).as_deref(),
        Some("If none comes by 22:14, it applies by itself then.")
    );
    assert_eq!(by_itself(Some(now), now, zone), None);
    assert_eq!(by_itself(None, now, zone), None);
}

/// The fleet row of a plan set for the next context reduction differs from
/// the reviewed row only in its mode: that is the same plan, waiting. A row
/// of another generation is a new plan.
#[test]
fn the_dialog_reads_a_set_plan_from_the_row_or_the_reply() {
    let original = plan(1, Some(ApplyMode::FreePoints));
    let offering = offering();
    assert_eq!(
        reviewed(&original, Some(&original), &offering, None, false),
        Apply::Ready
    );
    let set = plan(1, Some(ApplyMode::NextView));
    assert_eq!(
        reviewed(&original, Some(&set), &offering, None, false),
        Apply::AtNextView
    );
    assert_eq!(
        reviewed(
            &original,
            Some(&plan(2, Some(ApplyMode::NextView))),
            &offering,
            None,
            false
        ),
        Apply::Failed(NotApplied::Changed)
    );
    let read_set = read(fixture!("plan-change-view-v1/pending-next-view.json"));
    assert_eq!(
        reviewed(&original, Some(&original), &read_set, None, false),
        Apply::AtNextView
    );
    // A request on its way, from any window, shows as on its way.
    let sending = Submission {
        plan: original.clone(),
        state: Apply::SendingNextView,
        through: None,
    };
    assert!(sending.holds(&original) && !offered(&original, Some(&sending)));
    assert_eq!(
        reviewed(&original, Some(&set), &offering, Some(&sending), false),
        Apply::SendingNextView
    );
}

#[test]
fn the_mark_and_the_pane_line_say_it_waits_for_the_next_context_reduction() {
    let set = plan(1, Some(ApplyMode::NextView));
    assert_eq!(
        mark_label(&set),
        "A newer plan waits for the next context reduction. Open it."
    );
    assert_eq!(
        pane_line(&set),
        "A newer plan waits for the next context reduction"
    );
    assert_eq!(
        mark_note(&set).as_deref(),
        Some("at next context reduction")
    );
    let internal = Waiting {
        internal_only: Some(true),
        ..set
    };
    assert_eq!(
        mark_note(&internal).as_deref(),
        Some("at next context reduction \u{b7} internal details only")
    );
    assert_eq!(
        pane_line(&internal),
        "A newer plan waits for the next context reduction \u{b7} internal details only"
    );
    let waiting = plan(1, Some(ApplyMode::FreePoints));
    assert_eq!(mark_note(&waiting), None);
    assert_eq!(pane_line(&waiting), "A newer plan waits");
}

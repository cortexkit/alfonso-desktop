//! A module draft after Subconscious refused its plan or approval because
//! the saved settings changed under it.

use std::collections::BTreeMap;

use serde_json::json;

use super::level_tests::{HERE, THERE, answer, plan, setup, start};
use super::*;
use crate::panes::settings::levels::{Half, Read, Reads, test_data};
use crate::wire::settings::EditAction;

#[test]
fn a_split_generation_after_a_refusal_offers_a_new_read_not_an_endless_wait() {
    let (mut state, mut reads, mut review, key, _) = setup();
    let request = review.begin(&state, &reads, &key, HERE).unwrap();
    review.receive_plan(&state, &reads, &request.id, PlanAnswer::BaseChanged);
    let mixed = start(&mut reads, &key);
    answer(&mut state, &mut reads, &mixed, 5, 4);
    assert!(!review.after_read(&mut state, &reads, &key));
    assert_eq!(reads.status(&key), levels::Status::GenerationMismatch);
    let shown = review.comparison(&state, &reads, &key, HERE).unwrap();
    assert_eq!(shown.state, CompareState::Failed);
    assert!(review.close_comparison(&shown.id));
    assert_eq!(
        review.available(&state, &reads, &key, HERE),
        Err(Waiting::RereadFailed)
    );
    assert!(review.begin(&state, &reads, &key, HERE).is_err());
    let retry = start(&mut reads, &key);
    answer(&mut state, &mut reads, &retry, 5, 5);
    assert!(review.after_read(&mut state, &reads, &key));
    assert!(review.compare(&state, &reads, &key, HERE));
    let revision = fresh(&review, &state, &reads, &key);
    assert!(review.revise(&mut state, &reads, &revision));
    assert_eq!(
        review.begin(&state, &reads, &key, HERE).unwrap().bases["a"],
        5
    );
}

#[test]
fn another_window_cannot_discard_the_draft_while_the_owner_compares_it() {
    let (mut state, mut reads, mut review, key, _) = setup();
    let request = review.begin(&state, &reads, &key, HERE).unwrap();
    review.receive_plan(&state, &reads, &request.id, PlanAnswer::BaseChanged);
    let read = start(&mut reads, &key);
    answer(&mut state, &mut reads, &read, 3, 3);
    review.after_read(&mut state, &reads, &key);
    let revision = fresh(&review, &state, &reads, &key);
    assert_eq!(
        review.available(&state, &reads, &key, THERE),
        Err(Waiting::Elsewhere)
    );
    assert!(!review.discard_draft(&mut state, &key, THERE));
    assert!(review.draft_forms(&mut state, &key, THERE).is_none());
    assert!(review.close_comparison(&revision.compare));
    assert!(review.discard_draft(&mut state, &key, THERE));
}

#[test]
fn invalid_input_after_back_to_editing_blocks_review_until_fixed() {
    let (mut state, mut reads, mut review, key, _) = setup();
    let request = review.begin(&state, &reads, &key, HERE).unwrap();
    review.receive_plan(&state, &reads, &request.id, PlanAnswer::BaseChanged);
    let read = start(&mut reads, &key);
    answer(&mut state, &mut reads, &read, 3, 3);
    review.after_read(&mut state, &reads, &key);
    let revision = fresh(&review, &state, &reads, &key);
    assert!(review.close_comparison(&revision.compare));
    assert!(
        review
            .draft_forms(&mut state, &key, HERE)
            .unwrap()
            .type_value("/text", "bad")
    );
    review.draft_changed(&key);
    assert_eq!(state.drafts[&key].issues().len(), 1);
    assert!(!review.compare(&state, &reads, &key, HERE));
    assert!(review.begin(&state, &reads, &key, HERE).is_err());
    assert!(
        review
            .draft_forms(&mut state, &key, HERE)
            .unwrap()
            .type_value("/text", "7")
    );
    review.draft_changed(&key);
    assert!(review.compare(&state, &reads, &key, HERE));
}

/// Answers `read` with the limit saved now at `generation`, set by the
/// workspace's file.
fn saved(state: &mut SettingsState, reads: &mut Reads, read: &Read, generation: u64, limit: i64) {
    for half in [Half::Shown, Half::Above] {
        let show = test_data::show(
            read,
            half,
            generation,
            json!({"limit": limit}),
            json!({"/limit": "workspace"}),
        );
        assert!(reads.receive(state, read, half, Some(show)));
    }
}

fn fresh(review: &LevelReview, state: &SettingsState, reads: &Reads, key: &DraftKey) -> Revision {
    match review.comparison(state, reads, key, HERE).unwrap().state {
        CompareState::Fresh(revision) => revision,
        other => panic!("the comparison should show a fresh read, not {other:?}"),
    }
}

/// Only a read begun after the refusal shows the settings saved now: the
/// read already under way proves nothing, nor does another scope's, and a
/// read that fails offers only to read again. Once one is in, at the very
/// generation the draft was planned at, Review… opens the comparison and
/// never plans; the draft moves onto that read only at the person's press
/// of Revise draft…, keeping its edits, and the next review is a new press.
#[test]
fn a_conflict_waits_for_a_read_begun_after_it_and_only_revision_reopens_review() {
    let (mut state, mut reads, mut review, workspace, project) = setup();
    let request = review.begin(&state, &reads, &workspace, HERE).unwrap();
    let in_flight = start(&mut reads, &workspace);
    assert_eq!(
        review.receive_plan(&state, &reads, &request.id, PlanAnswer::BaseChanged),
        Some(Refresh {
            key: workspace.clone(),
            close_watch: true
        })
    );
    // The review that met the change goes on as its window's comparison.
    let comparison = review.comparison(&state, &reads, &workspace, HERE).unwrap();
    assert_eq!(comparison.state, CompareState::Reading);
    assert!(
        review
            .comparison(&state, &reads, &workspace, THERE)
            .is_none()
    );
    assert_eq!(
        review.available(&state, &reads, &workspace, HERE),
        Err(Waiting::Comparing)
    );
    assert_eq!(
        review.available(&state, &reads, &workspace, THERE),
        Err(Waiting::Elsewhere)
    );
    // A late answer to the refused request is given back and changes nothing.
    review.receive_plan(&state, &reads, &request.id, plan(&workspace, "late"));
    assert_eq!(
        review.take_discards(),
        BTreeMap::from([("late".into(), HERE)])
    );

    // Back to editing keeps the draft and the refusal.
    assert!(review.close_comparison(&comparison.id));
    assert!(!review.close_comparison(&comparison.id));
    assert_eq!(
        review.available(&state, &reads, &workspace, HERE),
        Err(Waiting::Rereading)
    );
    // The read under way when the refusal came is no proof, even newer.
    saved(&mut state, &mut reads, &in_flight, 3, 2);
    assert!(!review.after_read(&mut state, &reads, &workspace));
    assert_eq!(
        review.available(&state, &reads, &workspace, HERE),
        Err(Waiting::Rereading)
    );
    assert!(!review.compare(&state, &reads, &workspace, HERE));
    // Nor is another scope's.
    let other = start(&mut reads, &project);
    answer(&mut state, &mut reads, &other, 7, 7);
    assert!(!review.after_read(&mut state, &reads, &project));
    // A read begun after that fails offers to read again, never review.
    let failed = start(&mut reads, &workspace);
    assert!(reads.receive(&mut state, &failed, Half::Shown, None));
    assert!(!review.after_read(&mut state, &reads, &workspace));
    assert_eq!(
        review.available(&state, &reads, &workspace, HERE),
        Err(Waiting::RereadFailed)
    );
    assert!(review.begin(&state, &reads, &workspace, HERE).is_err());

    // A fresh read at the generation the draft was planned at.
    let again = start(&mut reads, &workspace);
    saved(&mut state, &mut reads, &again, 3, 2);
    assert!(review.after_read(&mut state, &reads, &workspace));
    assert_eq!(
        review.available(&state, &reads, &workspace, HERE),
        Err(Waiting::Compare)
    );
    assert!(review.begin(&state, &reads, &workspace, HERE).is_err());
    assert_eq!(state.drafts[&workspace].base_generation(), 3);
    assert!(review.compare(&state, &reads, &workspace, HERE));
    assert!(!review.compare(&state, &reads, &workspace, THERE));
    let revision = fresh(&review, &state, &reads, &workspace);

    // A newer read replaces the one shown: the press over the older one
    // does nothing, and the comparison shows the newer one.
    let newer = start(&mut reads, &workspace);
    assert!(
        review
            .comparison(&state, &reads, &workspace, HERE)
            .is_some()
    );
    assert!(!review.revise(&mut state, &reads, &revision));
    saved(&mut state, &mut reads, &newer, 3, 5);
    assert!(!review.revise(&mut state, &reads, &revision));
    let revision = fresh(&review, &state, &reads, &workspace);
    assert!(review.revise(&mut state, &reads, &revision));
    assert!(!review.revise(&mut state, &reads, &revision));
    assert!(
        review
            .comparison(&state, &reads, &workspace, HERE)
            .is_none()
    );
    assert_eq!(
        state.drafts[&workspace].held()[0].action,
        EditAction::Set(json!(4))
    );
    assert!(review.take_discards().is_empty());

    assert_eq!(review.available(&state, &reads, &workspace, HERE), Ok(()));
    let next = review.begin(&state, &reads, &workspace, HERE).unwrap();
    assert_eq!(next.bases["a"], 3);
    assert_eq!(serde_json::to_value(next.edits).unwrap()[0]["set"], 4);
}

/// The approval Subconscious refused is never sent again: its card is gone,
/// its digest goes back, and a press saved from its Approve reaches no
/// later review, even one that gets the same digest.
#[test]
fn an_approval_refused_for_changed_settings_is_never_usable_again() {
    let (mut state, mut reads, mut review, workspace, _) = setup();
    let request = review.begin(&state, &reads, &workspace, HERE).unwrap();
    review.receive_plan(&state, &reads, &request.id, plan(&workspace, "same"));
    let approve = review
        .card(&state, &reads, &workspace, HERE)
        .unwrap()
        .approve
        .unwrap();
    let sent = review
        .apply_sent(&state, &reads, &approve.plan, &approve.operation)
        .unwrap();
    assert!(
        review
            .receive_apply(&mut state, &reads, &sent, ApplyAnswer::BaseChanged)
            .is_some()
    );
    assert_eq!(
        review.take_discards(),
        BTreeMap::from([("same".into(), HERE)])
    );
    assert!(review.card(&state, &reads, &workspace, HERE).is_none());
    assert!(
        review
            .apply_sent(&state, &reads, &approve.plan, &approve.operation)
            .is_none()
    );
    let read = start(&mut reads, &workspace);
    // The file changed on disk; what the page shows of it reads the same.
    answer(&mut state, &mut reads, &read, 3, 3);
    assert!(review.after_read(&mut state, &reads, &workspace));
    let revision = fresh(&review, &state, &reads, &workspace);
    assert!(review.revise(&mut state, &reads, &revision));
    let again = review.begin(&state, &reads, &workspace, HERE).unwrap();
    review.receive_plan(&state, &reads, &again.id, plan(&workspace, "same"));
    let card = review.card(&state, &reads, &workspace, HERE).unwrap();
    assert!(
        review
            .apply_sent(&state, &reads, &approve.plan, &approve.operation)
            .is_none(),
        "the earlier press names the earlier review"
    );
    let fresh_press = card.approve.unwrap();
    assert!(
        review
            .apply_sent(&state, &reads, &fresh_press.plan, &fresh_press.operation)
            .is_some()
    );
}

/// A comparison belongs to the window that opened it. Another window's
/// press, a change to the draft, a discard or a schema change each leave
/// a saved Revise press with nothing to act on.
#[test]
fn a_revision_holds_only_for_its_window_its_draft_and_its_schema() {
    let (mut state, mut reads, mut review, workspace, _) = setup();
    let request = review.begin(&state, &reads, &workspace, HERE).unwrap();
    review.receive_plan(&state, &reads, &request.id, PlanAnswer::BaseChanged);
    let read = start(&mut reads, &workspace);
    saved(&mut state, &mut reads, &read, 3, 2);
    review.after_read(&mut state, &reads, &workspace);
    let revision = fresh(&review, &state, &reads, &workspace);
    let mut foreign = revision.clone();
    foreign.compare.owner = THERE;
    assert!(!review.revise(&mut state, &reads, &foreign));

    // The person changes the draft: the comparison closes, the refusal stays.
    review.draft_changed(&workspace);
    assert!(
        review
            .comparison(&state, &reads, &workspace, HERE)
            .is_none()
    );
    assert!(!review.revise(&mut state, &reads, &revision));
    assert_eq!(
        review.available(&state, &reads, &workspace, HERE),
        Err(Waiting::Compare)
    );
    assert!(review.compare(&state, &reads, &workspace, HERE));
    let revision = fresh(&review, &state, &reads, &workspace);
    review.retire_module_reviews("a");
    assert!(!review.revise(&mut state, &reads, &revision));

    assert!(review.compare(&state, &reads, &workspace, HERE));
    let revision = fresh(&review, &state, &reads, &workspace);
    assert!(review.discard_draft(&mut state, &workspace, HERE));
    assert!(!review.revise(&mut state, &reads, &revision));
    assert!(!state.drafts.contains_key(&workspace));
}

/// Budgets' draft of the spending limits keeps its own rule: it moves onto
/// a newer read by itself, opens no comparison, and a read at the same
/// generation leaves it waiting.
#[test]
fn the_spending_limits_draft_still_moves_onto_a_newer_read_by_itself() {
    let limits = crate::panes::spending::settings::key();
    let ordinary = DraftKey::new(&limits.module_id, crate::wire::settings::Level::User);
    let schema = crate::wire::settings::decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": limits.module_id, "schema_digest": "example",
            "schema": {"properties": {
                "limit": {"type":"integer", "default":1},
                "spend_limits": {"type":"object", "properties": {
                    "overall": {"type":"object", "properties":{"day_usd":{"type":"number"}}}
                }}
            }}
        }))
        .unwrap(),
    )
    .unwrap();
    let mut state = SettingsState::default();
    state.schemas.insert(limits.module_id.clone(), Ok(schema));
    let mut reads = Reads::default();
    for (key, path, value) in [
        (&ordinary, "/limit", json!(4)),
        (&limits, "/spend_limits/overall", json!({"day_usd":4})),
    ] {
        let read = start(&mut reads, key);
        answer(&mut state, &mut reads, &read, 3, 3);
        assert!(
            state
                .draft_forms(key)
                .unwrap()
                .stage(path, EditAction::Set(value))
        );
    }
    let mut review = LevelReview::default();
    review.rebase.insert(
        limits.clone(),
        Rebase {
            after_generation: Some(3),
            after_read: reads.started_id(&limits),
            read_returned: false,
        },
    );
    assert_eq!(
        review.available(&state, &reads, &limits, HERE),
        Err(Waiting::BaseChanged)
    );
    assert!(!review.compare(&state, &reads, &limits, HERE));
    let same = start(&mut reads, &limits);
    let show = |read: &Read, half, generation| {
        test_data::show(
            read,
            half,
            generation,
            json!({"limit": 1}),
            json!({"/limit": "default"}),
        )
    };
    for half in [Half::Shown, Half::Above] {
        assert!(reads.receive(&mut state, &same, half, Some(show(&same, half, 3))));
    }
    assert!(!review.after_read(&mut state, &reads, &limits));
    assert_eq!(
        review.available(&state, &reads, &limits, HERE),
        Err(Waiting::BaseChanged)
    );
    let newer = start(&mut reads, &limits);
    for half in [Half::Shown, Half::Above] {
        assert!(reads.receive(&mut state, &newer, half, Some(show(&newer, half, 4))));
    }
    assert!(review.after_read(&mut state, &reads, &limits));
    assert_eq!(state.drafts[&limits].base_generation(), 4);
    assert_eq!(state.drafts[&ordinary].base_generation(), 3);
    assert_eq!(state.drafts[&ordinary].held()[0].path, "/limit");
    assert!(review.comparison(&state, &reads, &limits, HERE).is_none());
    assert_ne!(
        review.available(&state, &reads, &limits, HERE),
        Err(Waiting::BaseChanged)
    );
}

/// A read after the refusal whose shown half answers only with settings
/// older than those held: that answer is never taken, but once the other
/// half is in, the read is over, so the person can read again instead of
/// waiting for another answer to this read. The held pair stays as it was.
#[test]
fn an_older_answer_after_a_refusal_ends_the_read_and_offers_a_new_one() {
    let (mut state, mut reads, mut review, key, _) = setup();
    let request = review.begin(&state, &reads, &key, HERE).unwrap();
    review.receive_plan(&state, &reads, &request.id, PlanAnswer::BaseChanged);
    let older = start(&mut reads, &key);
    let show = |read: &Read, half, generation| {
        test_data::show(
            read,
            half,
            generation,
            json!({"limit": 1}),
            json!({"/limit": "default"}),
        )
    };
    assert!(!reads.receive(
        &mut state,
        &older,
        Half::Shown,
        Some(show(&older, Half::Shown, 2))
    ));
    // The other half hasn't answered yet: the read is still under way.
    assert_eq!(reads.status(&key), levels::Status::Reading);
    assert_eq!(
        review.comparison(&state, &reads, &key, HERE).unwrap().state,
        CompareState::Reading
    );
    assert!(reads.receive(
        &mut state,
        &older,
        Half::Above,
        Some(show(&older, Half::Above, 3))
    ));
    assert_eq!(reads.status(&key), levels::Status::GenerationMismatch);
    assert!(reads.pair(&state, &key).is_none());
    assert_eq!(state.show_pairs[&key].shown.base_generation, 3);
    let shown = review.comparison(&state, &reads, &key, HERE).unwrap();
    assert_eq!(shown.state, CompareState::Failed);
    assert!(review.close_comparison(&shown.id));
    assert_eq!(
        review.available(&state, &reads, &key, HERE),
        Err(Waiting::RereadFailed)
    );
    let again = start(&mut reads, &key);
    answer(&mut state, &mut reads, &again, 3, 3);
    assert!(review.after_read(&mut state, &reads, &key));
    assert_eq!(
        review.available(&state, &reads, &key, HERE),
        Err(Waiting::Compare)
    );
}

/// A read after the refusal that comes back through another workspace is
/// never compared or taken: the level waits, as before, for the registry
/// to be listed again before it reads that workspace again, and then the
/// comparison can show the right one.
#[test]
fn a_read_through_the_wrong_workspace_after_a_refusal_is_never_compared() {
    let (mut state, mut reads, mut review, key, _) = setup();
    let request = review.begin(&state, &reads, &key, HERE).unwrap();
    review.receive_plan(&state, &reads, &request.id, PlanAnswer::BaseChanged);
    let wrong = start(&mut reads, &key);
    let mut shown = test_data::show(
        &wrong,
        Half::Shown,
        4,
        json!({"limit": 2}),
        json!({"/limit": "workspace"}),
    );
    test_data::layer(
        &mut shown,
        "workspace",
        Some("X"),
        None,
        json!({"limit": 2}),
    );
    assert!(reads.receive(&mut state, &wrong, Half::Shown, Some(shown)));
    assert_eq!(reads.status(&key), levels::Status::WorkspaceMismatch);
    assert_eq!(state.show_pairs[&key].shown.base_generation, 3);
    let compared = review.comparison(&state, &reads, &key, HERE).unwrap();
    assert_eq!(compared.state, CompareState::Failed);
    assert!(review.close_comparison(&compared.id));
    assert_eq!(
        review.available(&state, &reads, &key, HERE),
        Err(Waiting::RereadFailed)
    );
    assert!(!review.compare(&state, &reads, &key, HERE));
    assert!(review.begin(&state, &reads, &key, HERE).is_err());
    // The same registry listing never reads that workspace again.
    assert!(
        reads
            .begin(key.clone(), None, &test_data::registry(), 1)
            .is_none()
    );
    let listed_again = reads
        .begin(key.clone(), None, &test_data::registry(), 2)
        .unwrap();
    answer(&mut state, &mut reads, &listed_again, 3, 3);
    assert!(review.after_read(&mut state, &reads, &key));
    assert!(review.compare(&state, &reads, &key, HERE));
}

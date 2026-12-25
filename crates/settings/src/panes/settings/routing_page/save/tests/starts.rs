//! When Save changes works, and what one press of it stands for.

use super::*;
use crate::wire::settings::{Edit, EditAction};

#[test]
fn a_press_names_the_module_the_saved_settings_and_every_edit() {
    let rig = Rig::changed();
    let operation = rig.operation().unwrap();
    assert_eq!(operation.kind, "config.plan");
    let sample = sample(PAGE_CHANGE);
    let named = json!({
        "module": "striatum", "base": sample["base"], "edits": sample["edits"]
    });
    assert_eq!(
        serde_json::from_str::<Value>(&operation.target).unwrap(),
        named
    );

    // Another value, a removal and other saved settings are each another
    // operation.
    let removal = json!([
        {"module_id": "striatum", "layer": "user", "path": STRATEGY, "remove": true}
    ]);
    for (pointer, value) in [("/edits/0/set", json!(2190)), ("/edits", removal.clone())] {
        let changed = with(sample.clone(), pointer, value);
        let other = Rig::unchanged().drafted(&changed).operation().unwrap();
        assert_ne!(other, operation, "{pointer}");
        let target: Value = serde_json::from_str(&other.target).unwrap();
        assert_eq!(target["edits"], changed["edits"]);
    }
    let base = |digest: &str| Base {
        generation: GENERATION,
        digest: Some(digest.into()),
    };
    let edits = [Edit {
        action: EditAction::Remove,
        ..key().edit(STRATEGY.into(), EditAction::Remove)
    }];
    assert_ne!(
        operation_of(&base("sha256:1111"), &edits),
        operation_of(&base("sha256:2222"), &edits)
    );
}

/// Every state in which Save changes is off, with why.
#[test]
fn save_is_off_while_anything_is_open_and_a_press_sends_nothing() {
    let changed = sample(PAGE_CHANGE);
    let unknown = with(changed.clone(), "/changes/complete", json!(false));
    let elsewhere =
        json!([{"path": "/retention/account_observation_days", "before": 30, "after": 14}]);
    let other = with(changed.clone(), "/changes/other", elsewhere);
    let two_scopes = with(changed.clone(), "/edits/0/layer", json!("workspace"));
    let next = |mut rig: Rig, turns: usize| {
        assert_eq!(rig.draft.press(&another(), By::Press), Ok(()));
        for _ in 0..turns {
            rig.turn();
        }
        rig
    };
    let failed = |failure: Failure| {
        let mut rig = next(Rig::changed(), 1);
        assert!(rig.draft.answered(rig.read.unwrap(), Err(failure)));
        rig
    };
    let mut unread = Rig::changed();
    unread.computer = Computer::unread();
    let mut unserved = Rig::changed();
    unserved.draft.set_eligible(false);
    for (why, mut rig, not_yet) in [
        ("no change", Rig::unchanged(), NotYet::Unsettled),
        ("one waits", next(Rig::changed(), 0), NotYet::Unsettled),
        ("one is out", next(Rig::changed(), 1), NotYet::Unsettled),
        (
            "one failed",
            failed(Failure::Unreachable),
            NotYet::Unsettled,
        ),
        (
            "stale",
            failed(Failure::SettingsChanged(None)),
            NotYet::Unsettled,
        ),
        ("not served", unserved, NotYet::Unsettled),
        ("a save runs", Rig::planning(), NotYet::Unsettled),
        (
            "the effect isn't known",
            Rig::unchanged().drafted(&unknown),
            NotYet::EffectUnknown,
        ),
        (
            "a change made elsewhere",
            Rig::unchanged().drafted(&other),
            NotYet::Unsavable(Unsavable::NotHere),
        ),
        (
            "an edit for another scope",
            Rig::unchanged().drafted(&two_scopes),
            NotYet::Unsavable(Unsavable::NotHere),
        ),
        (
            "the settings aren't read",
            unread,
            NotYet::Unsavable(Unsavable::Unread),
        ),
    ] {
        assert_eq!(rig.operation(), Err(not_yet), "{why}");
        let shown = Rig::changed().operation().unwrap();
        rig.turn();
        assert!(!rig.tries(&shown), "{why}");
        assert_eq!(rig.turn(), [Value::Null; 0], "{why}");
    }
}

#[test]
fn a_press_on_a_draft_that_is_another_one_by_now_sends_nothing() {
    let mut rig = Rig::changed();
    let shown = rig.operation().unwrap();
    let other = with(sample(PAGE_CHANGE), "/edits/0/set", json!(2190));
    rig = rig.drafted(&other);
    assert!(rig.operation().is_ok());
    assert!(!rig.tries(&shown));
    assert!(!rig.save.runs());
    rig.sends(&[]);
}
